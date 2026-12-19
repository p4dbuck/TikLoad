//! Import/export layer.
//!
//! The flagship feature here is the schema-adaptive 4K Tokkit importer. 4K
//! Tokkit's SQLite schema is proprietary and has changed across releases, so we
//! never hard-code a single layout. Instead we:
//!   1. discover every user table and its columns,
//!   2. score tables to find the subscriptions table and (optionally) the media
//!      table,
//!   3. map columns by case/underscore-insensitive synonyms,
//!   4. preserve the complete original row in `legacyRaw` for future remapping,
//!   5. fold the legacy rows into the canonical `Subscriptions` / `Media` tables,
//!   6. optionally index files that 4K Tokkit already downloaded next to its DB.
//!
//! The same importer handles 4K Tokkit subscription exports (JSON and legacy
//! CSV), TikLoad's own exports and TikLoad SQLite backups.

use crate::db::{self, quote_ident};
use crate::extract::trim_title;
use crate::models::*;
use crate::paths::{self, AppPaths, safe_file_component};
use crate::store;
use anyhow::{Context, Result, bail};
use regex::Regex;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_RAW_JSON: usize = 32_000;
const MAX_WALK_DEPTH: usize = 4;
const MAX_SCANNED_FILES: usize = 500_000;
const MEDIA_EXTS: [&str; 7] = ["mp4", "webm", "mov", "m4v", "jpg", "jpeg", "png"];

// ---------------------------------------------------------------------------
// Public inspect
// ---------------------------------------------------------------------------

pub fn inspect_file(path: &Path) -> Result<ImportPreview> {
    let meta =
        std::fs::metadata(path).with_context(|| format!("Файл не найден: {}", path.display()))?;
    if !meta.is_file() {
        bail!("Это не файл: {}", path.display());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut preview = ImportPreview {
        path: path.to_string_lossy().to_string(),
        file_size: meta.len() as i64,
        source_dir: path.parent().map(|p| p.to_string_lossy().to_string()),
        ..Default::default()
    };
    match ext.as_str() {
        "json" => inspect_json_or_csv(path, true, &mut preview)?,
        "csv" => inspect_json_or_csv(path, false, &mut preview)?,
        "sqlite" | "sqlite3" | "db" | "backup" | "bak" | "" => inspect_sqlite(path, &mut preview)?,
        _ => {
            // Sniff the header: SQLite files sometimes have unusual extensions.
            if looks_like_sqlite(path) {
                inspect_sqlite(path, &mut preview)?;
            } else if looks_like_json(path) {
                inspect_json_or_csv(path, true, &mut preview)?;
            } else if looks_like_csv(path) {
                inspect_json_or_csv(path, false, &mut preview)?;
            } else {
                preview.source_kind = ImportSourceKind::Unknown;
                preview.warnings.push("Формат файла не распознан. Ожидается SQLite база 4K Tokkit, JSON или CSV экспорт подписок.".into());
            }
        }
    }
    Ok(preview)
}

fn looks_like_sqlite(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| b.starts_with(b"SQLite format 3\0"))
        .unwrap_or(false)
}

fn looks_like_json(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| {
            b.iter()
                .find(|c| !c.is_ascii_whitespace())
                .map(|c| *c == b'{' || *c == b'[')
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

fn looks_like_csv(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| {
            let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
            head.lines()
                .next()
                .map(|l| l.contains(',') || l.contains(';'))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

fn inspect_sqlite(path: &Path, preview: &mut ImportPreview) -> Result<()> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("Не удалось открыть SQLite файл {}", path.display()))?;
    let tables = db::list_tables(&conn)?;
    let our_db = is_tikload_schema(&tables);
    preview.source_kind = if our_db {
        ImportSourceKind::TikLoadBackup
    } else {
        ImportSourceKind::TokkitSqlite
    };
    let subs_table = find_subscription_table(&tables);
    let media_table = find_media_table(&tables, subs_table.as_ref().map(|(n, _)| n.as_str()));

    for (name, cols) in &tables {
        let row_count: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {}", quote_ident(name)),
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let (role, mapped) = if Some(name.as_str()) == subs_table.as_ref().map(|(n, _)| n.as_str())
        {
            let mapping = map_subscription_columns(cols);
            (
                "subscriptions".to_string(),
                mapping
                    .into_iter()
                    .map(|(f, (c, _))| (f.to_string(), c))
                    .collect::<Vec<_>>(),
            )
        } else if Some(name.as_str()) == media_table.as_ref().map(|(n, _)| n.as_str()) {
            let mapping = map_media_columns(cols);
            (
                "media".to_string(),
                mapping
                    .into_iter()
                    .map(|(f, (c, _))| (f.to_string(), c))
                    .collect::<Vec<_>>(),
            )
        } else if is_internal_table(name, our_db) {
            ("internal".to_string(), Vec::new())
        } else {
            let lower = name.to_ascii_lowercase();
            let role = if lower.contains("setting")
                || lower.contains("pref")
                || lower.contains("config")
            {
                "settings"
            } else if lower.contains("subscription")
                || lower.contains("media")
                || lower.contains("download")
                || lower.contains("video")
            {
                "legacy"
            } else {
                "other"
            };
            (role.to_string(), Vec::new())
        };
        preview.tables.push(LegacyTableInfo {
            name: name.clone(),
            row_count,
            columns: cols.clone(),
            role,
            mapped_columns: mapped,
        });
    }
    if let Some((name, cols)) = &subs_table {
        preview.subscriptions_found = preview
            .tables
            .iter()
            .find(|t| &t.name == name)
            .map(|t| t.row_count)
            .unwrap_or(0);
        let mapping = map_subscription_columns(cols);
        preview.detected_columns = mapping
            .into_iter()
            .map(|(f, (c, _))| (f.to_string(), c))
            .collect();
        preview.warnings.push("Схема 4K Tokkit определяется автоматически: таблица подписок и таблица медиа находятся по именам таблиц и названиям колонок. Исходные строки сохраняются в legacyRaw.".into());
    } else {
        preview.warnings.push("В файле не найдена таблица подписок. Импорт подписок невозможен, но файлы из папки рядом с базой всё ещё можно проиндексировать вручную через CLI.".into());
    }
    if let Some((name, _)) = &media_table {
        preview.media_found = preview
            .tables
            .iter()
            .find(|t| &t.name == name)
            .map(|t| t.row_count)
            .unwrap_or(0);
    } else {
        preview.warnings.push("Таблица медиа не распознана — TikLoad импортирует подписки и проиндексирует уже скачанные файлы из папки базы (если включено связывание файлов).".into());
    }
    preview.can_import = subs_table.is_some();
    Ok(())
}

fn is_internal_table(name: &str, our_db: bool) -> bool {
    if !our_db {
        return false;
    }
    matches!(
        name,
        "SchemaMigrations" | "Settings" | "ImportHistory" | "DownloadQueue" | "sqlite_sequence"
    )
}

fn is_tikload_schema(tables: &[(String, Vec<String>)]) -> bool {
    let has_migrations = tables.iter().any(|(n, _)| n == "SchemaMigrations");
    let subs = tables
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("Subscriptions"));
    match subs {
        Some((_, cols)) => {
            let lower: Vec<String> = cols.iter().map(|c| c.to_ascii_lowercase()).collect();
            has_migrations
                && lower.iter().any(|c| c == "foldername")
                && lower.iter().any(|c| c == "metadatajson")
        }
        None => false,
    }
}

fn inspect_json_or_csv(path: &Path, is_json: bool, preview: &mut ImportPreview) -> Result<()> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Не удалось прочитать {}", path.display()))?;
    if is_json {
        let value: Value = serde_json::from_str(&text).context("Некорректный JSON")?;
        let items =
            extract_export_items(&value).context("В JSON не найден массив subscriptions")?;
        preview.source_kind = if value.get("app").and_then(Value::as_str) == Some("TikLoad") {
            ImportSourceKind::TikLoadJson
        } else {
            ImportSourceKind::TokkitJson
        };
        preview.subscriptions_found = items.len() as i64;
        preview.can_import = !items.is_empty();
        preview.detected_columns = vec![
            ("type".into(), "type / subscriptionType".into()),
            ("name".into(), "name / username / query".into()),
            ("url".into(), "url / link".into()),
            ("folderName".into(), "folderName / folder".into()),
        ];
        if items.is_empty() {
            preview
                .warnings
                .push("Экспорт не содержит подписок.".into());
        } else if preview.source_kind == ImportSourceKind::TokkitJson {
            preview.warnings.push("Экспорт 4K Tokkit читается в гибком режиме: ключи подписок (type, name, url, folderName, настройки) сопоставляются автоматически.".into());
        }
    } else {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(text.as_bytes());
        let headers = reader
            .headers()
            .map(|h| h.iter().map(|s| s.trim().to_string()).collect::<Vec<_>>())
            .unwrap_or_default();
        let records: Vec<csv::StringRecord> = reader.records().filter_map(|r| r.ok()).collect();
        preview.source_kind = ImportSourceKind::TokkitCsv;
        preview.subscriptions_found = records.len() as i64;
        preview.can_import = !records.is_empty();
        let mapping = map_csv_columns(&headers);
        preview.detected_columns = mapping
            .iter()
            .map(|(f, idx)| {
                (
                    f.to_string(),
                    headers.get(*idx).cloned().unwrap_or_default(),
                )
            })
            .collect();
        if headers.is_empty() && !records.is_empty() {
            preview.can_import = true;
            preview.warnings.push(
                "CSV без заголовков: первая колонка будет обработана как ссылка/имя подписки."
                    .into(),
            );
        } else if mapping.is_empty() {
            preview.warnings.push("В заголовках CSV не найдены привычные колонки (type, name, url). Импорт попробует разобрать каждую строку как ссылку/имя.".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Column mapping (schema-adaptive)
// ---------------------------------------------------------------------------

fn normalize_col(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

const SUB_ALIASES: &[(&str, &[&str])] = &[
    (
        "id",
        &[
            "id",
            "subscriptionid",
            "subid",
            "subscriptionkey",
            "uuid",
            "guid",
        ],
    ),
    (
        "kind",
        &[
            "type",
            "subscriptiontype",
            "kind",
            "category",
            "feedtype",
            "targettype",
            "subtype",
            "sourcetype",
            "downloadtype",
        ],
    ),
    (
        "name",
        &[
            "name",
            "subscriptionname",
            "username",
            "user",
            "query",
            "target",
            "value",
            "searchtext",
            "handle",
            "nickname",
            "account",
            "accountname",
            "hashtag",
            "urlname",
            "identifier",
            "key",
        ],
    ),
    (
        "title",
        &[
            "title",
            "displayname",
            "fullname",
            "description",
            "caption",
            "label",
        ],
    ),
    (
        "url",
        &[
            "url",
            "link",
            "sourceurl",
            "targeturl",
            "subscriptionurl",
            "weburl",
            "originalurl",
            "input",
        ],
    ),
    (
        "folder",
        &[
            "foldername",
            "folder",
            "directory",
            "path",
            "outputfolder",
            "savedirectory",
            "subfolder",
            "outputpath",
            "targetfolder",
        ],
    ),
    (
        "avatar",
        &[
            "avatarurl",
            "avatar",
            "photourl",
            "profileurl",
            "thumbnail",
            "imageurl",
            "picture",
        ],
    ),
    (
        "externalId",
        &[
            "externalid",
            "secuid",
            "userid",
            "uid",
            "challengeid",
            "musicid",
            "collectionid",
            "remoteid",
        ],
    ),
    ("pinned", &["pinned", "ispinned", "pin", "pinnedstate"]),
    (
        "autoUpdate",
        &[
            "autoupdate",
            "automaticupdate",
            "updateautomatically",
            "updateenabled",
            "autoupdateenabled",
            "auto",
        ],
    ),
    (
        "earliest",
        &[
            "earliestmediareached",
            "earliestmedia",
            "earliest",
            "oldestmedia",
        ],
    ),
    (
        "fully",
        &[
            "fullydownloaded",
            "isfullydownloaded",
            "completed",
            "complete",
            "fully",
        ],
    ),
    (
        "uninterrupted",
        &[
            "downloadwithoutinterruptions",
            "withoutinterruptions",
            "uninterrupted",
            "nodownloadlimit",
            "downloadall",
            "downloadwithoutpause",
            "disablebatchpause",
        ],
    ),
    (
        "lastUpdate",
        &[
            "lastupdatetime",
            "lastupdate",
            "lastcheckedat",
            "lastcheck",
            "lastsyncedat",
            "lastsync",
            "lastrefreshtime",
            "updatedat",
            "modificationtime",
            "modifiedat",
        ],
    ),
    (
        "created",
        &[
            "createdat",
            "created",
            "creationtime",
            "createtime",
            "addedat",
            "insertedat",
            "dateadded",
        ],
    ),
    (
        "lastMediaId",
        &["lastmediaid", "lastitemid", "lastvideoid", "latestmediaid"],
    ),
    (
        "includeFeed",
        &["includefeed", "downloadfeed", "withfeed", "feed"],
    ),
    (
        "includeLiked",
        &[
            "includeliked",
            "downloadliked",
            "withliked",
            "liked",
            "likedvideos",
        ],
    ),
    (
        "includeFavorites",
        &[
            "includefavorites",
            "downloadfavorites",
            "withfavorites",
            "favorites",
            "favourites",
            "bookmarks",
        ],
    ),
];

const MEDIA_ALIASES: &[(&str, &[&str])] = &[
    (
        "subId",
        &[
            "subscriptionid",
            "subid",
            "subscription",
            "parentid",
            "ownerid",
            "sourceid",
            "targetid",
            "sub",
        ],
    ),
    (
        "platformId",
        &[
            "platformid",
            "mediaid",
            "videoid",
            "awemeid",
            "itemid",
            "postid",
            "tiktokid",
            "clipid",
            "id",
            "guid",
        ],
    ),
    (
        "webUrl",
        &[
            "weburl",
            "url",
            "link",
            "videourl",
            "posturl",
            "sourceurl",
            "originalurl",
            "shareurl",
        ],
    ),
    (
        "description",
        &[
            "description",
            "desc",
            "caption",
            "title",
            "text",
            "content",
            "name",
        ],
    ),
    (
        "createTime",
        &[
            "createtime",
            "publishedat",
            "timestamp",
            "uploaddate",
            "date",
            "publishtime",
        ],
    ),
    (
        "authorName",
        &[
            "authorname",
            "author",
            "username",
            "uniqueid",
            "uploader",
            "creator",
            "nickname",
            "accountname",
            "owner",
        ],
    ),
    (
        "filePath",
        &[
            "filepath",
            "localpath",
            "downloadpath",
            "savedpath",
            "outputpath",
            "fullpath",
            "path",
            "file",
            "filename",
            "location",
            "destination",
        ],
    ),
    ("fileSize", &["filesize", "size", "bytes", "totalsize"]),
    (
        "status",
        &[
            "status",
            "state",
            "downloadstatus",
            "isdownloaded",
            "downloaded",
            "completed",
            "isdone",
            "done",
        ],
    ),
    (
        "coverUrl",
        &[
            "coverurl",
            "cover",
            "thumbnailurl",
            "thumbnail",
            "preview",
            "imageurl",
            "poster",
        ],
    ),
    ("type", &["mediatype", "type", "kind", "filetype"]),
    (
        "durationMs",
        &["durationms", "duration", "length", "durationseconds"],
    ),
    (
        "downloadedAt",
        &[
            "downloadedat",
            "downloadtime",
            "completedat",
            "savedat",
            "finishedat",
        ],
    ),
    ("resolution", &["resolution", "quality", "dimensions"]),
];

fn map_columns(cols: &[String], aliases: &[(&str, &[&str])]) -> HashMap<String, (String, usize)> {
    let normalized: Vec<(usize, String)> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| (i, normalize_col(c)))
        .collect();
    let mut used = HashSet::new();
    let mut out = HashMap::new();
    for (field, candidates) in aliases {
        'candidates: for alias in *candidates {
            for (idx, norm) in &normalized {
                if norm == alias && !used.contains(idx) {
                    out.insert((*field).to_string(), (cols[*idx].clone(), *idx));
                    used.insert(*idx);
                    break 'candidates;
                }
            }
        }
    }
    out
}

fn map_subscription_columns(cols: &[String]) -> HashMap<String, (String, usize)> {
    map_columns(cols, SUB_ALIASES)
}

fn map_media_columns(cols: &[String]) -> HashMap<String, (String, usize)> {
    map_columns(cols, MEDIA_ALIASES)
}

fn find_subscription_table(tables: &[(String, Vec<String>)]) -> Option<(String, Vec<String>)> {
    let mut best: Option<(i32, String, Vec<String>)> = None;
    for (name, cols) in tables {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "sqlite_sequence" | "importhistory" | "downloadqueue" | "schemamigrations" | "settings"
        ) {
            continue;
        }
        let mapping = map_subscription_columns(cols);
        let mut score = 0i32;
        if lower == "subscriptions" {
            score += 10;
        } else if lower.contains("subscription") {
            score += 6;
        } else if lower.contains("sub") {
            score += 2;
        }
        let has_identity = mapping.contains_key("name") || mapping.contains_key("url");
        if !has_identity {
            continue;
        }
        if mapping.contains_key("kind") {
            score += 2;
        }
        if mapping.contains_key("url") {
            score += 1;
        }
        if mapping.contains_key("folder") {
            score += 1;
        }
        if mapping.len() >= 4 {
            score += 1;
        }
        // A table with generic columns only (e.g. a single "name" + many unrelated fields) loses to a dedicated one.
        if lower.contains("history") || lower.contains("log") || lower.contains("queue") {
            score -= 4;
        }
        if score > 0 && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, name.clone(), cols.clone()));
        }
    }
    best.map(|(_, n, c)| (n, c))
}

fn find_media_table(
    tables: &[(String, Vec<String>)],
    subs_table: Option<&str>,
) -> Option<(String, Vec<String>)> {
    let mut best: Option<(i32, String, Vec<String>)> = None;
    for (name, cols) in tables {
        if Some(name.as_str()) == subs_table {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let mapping = map_media_columns(cols);
        let mut score = 0i32;
        if lower.contains("media")
            || lower.contains("video")
            || lower.contains("post")
            || lower.contains("download")
            || lower.contains("item")
            || lower.contains("content")
        {
            score += 3;
        }
        if lower.contains("history")
            || lower.contains("log")
            || lower.contains("queue")
            || lower.contains("setting")
            || lower.contains("subscri")
        {
            score -= 3;
        }
        if mapping.contains_key("subId") {
            score += 2;
        }
        if mapping.contains_key("platformId") {
            score += 1;
        }
        if mapping.contains_key("webUrl") {
            score += 1;
        }
        if mapping.contains_key("filePath") {
            score += 2;
        }
        if mapping.contains_key("description") || mapping.contains_key("title") {
            score += 1;
        }
        let has_identity = mapping.contains_key("platformId")
            || mapping.contains_key("webUrl")
            || mapping.contains_key("filePath");
        if !has_identity {
            continue;
        }
        if score >= 4 && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, name.clone(), cols.clone()));
        }
    }
    best.map(|(_, n, c)| (n, c))
}

// ---------------------------------------------------------------------------
// Legacy row access helpers
// ---------------------------------------------------------------------------

fn value_ref_to_json(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).to_string()),
        ValueRef::Blob(_) => Value::Null,
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 {
                    format!("{}", f as i64)
                } else {
                    n.to_string()
                }
            } else {
                n.to_string()
            }
        }
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn value_to_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        Value::String(s) => {
            let l = s.trim().to_ascii_lowercase();
            match l.as_str() {
                "1" | "true" | "yes" | "y" | "on" | "enabled" | "all" | "pinned" | "да" => {
                    Some(true)
                }
                "0" | "false" | "no" | "n" | "off" | "disabled" | "none" | "нет" | "" => {
                    Some(false)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn value_to_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f as i64)),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

/// Parse timestamps in seconds, milliseconds, ISO-8601 or SQLite datetime form.
fn parse_timestamp(v: &Value) -> Option<i64> {
    if let Some(i) = value_to_i64(v) {
        return normalize_epoch(i);
    }
    let s = value_to_string(v);
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&s) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d",
    ] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&s, fmt) {
            return Some(dt.and_utc().timestamp());
        }
        if let Ok(d) = chrono::NaiveDate::parse_from_str(&s, fmt) {
            return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
        }
    }
    None
}

fn normalize_epoch(i: i64) -> Option<i64> {
    let secs = if i > 10_000_000_000 { i / 1000 } else { i };
    if secs > 946_684_800 && secs < 4_102_444_800 {
        Some(secs)
    } else {
        None
    }
}

fn canonical_json(raw: &Value) -> String {
    let s = serde_json::to_string(raw).unwrap_or_else(|_| "{}".into());
    if s.len() > MAX_RAW_JSON {
        // Do not cut in the middle of a UTF-8 sequence or escape sequence.
        let mut end = MAX_RAW_JSON;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &s[..end])
    } else {
        s
    }
}

fn stable_id(prefix: &str, parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0u8]);
    }
    let digest = format!("{:x}", h.finalize());
    format!("{prefix}{}", &digest[..24])
}

fn extract_platform_id(text: &str) -> Option<String> {
    let re = Regex::new(r"(\d{15,25})").ok()?;
    re.find_iter(text).last().map(|m| m.as_str().to_string())
}

// ---------------------------------------------------------------------------
// Row mapping into NewSubscription
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct LegacySubscriptionRow {
    legacy_id: String,
    name: String,
    title: String,
    url: String,
    folder: Option<String>,
    avatar: Option<String>,
    external_id: Option<String>,
    pinned: bool,
    auto_update: Option<bool>,
    earliest_reached: Option<i64>,
    fully_downloaded: Option<bool>,
    uninterrupted: bool,
    last_update: Option<i64>,
    include_feed: Option<bool>,
    include_liked: Option<bool>,
    include_favorites: Option<bool>,
    kind: SubscriptionKind,
    raw: Value,
}

fn guess_kind(
    raw_kind: &str,
    name: &str,
    url: &str,
    folder: Option<&str>,
    include_liked: Option<bool>,
    include_favorites: Option<bool>,
) -> SubscriptionKind {
    let kind_trim = raw_kind.trim();
    let is_numeric = !kind_trim.is_empty() && kind_trim.chars().all(|c| c.is_ascii_digit());
    if !is_numeric {
        if let Some(kind) = SubscriptionKind::parse(kind_trim) {
            return kind;
        }
    }
    let lk = raw_kind.to_ascii_lowercase();
    let ln = name.to_ascii_lowercase();
    let lu = url.to_ascii_lowercase();
    let lf = folder.unwrap_or("").to_ascii_lowercase();
    let all = format!("{lk} {ln} {lu} {lf}");
    if all.contains("favorite")
        || all.contains("favourite")
        || all.contains("bookmark")
        || include_favorites == Some(true) && include_liked != Some(true) && !all.contains("/@")
    {
        return SubscriptionKind::Favorites;
    }
    if all.contains("liked")
        || all.contains("likes")
        || include_liked == Some(true) && !all.contains("/@")
    {
        return SubscriptionKind::Liked;
    }
    if all.contains("trend")
        || all.contains("foryou")
        || all.contains("popular")
        || all.contains("discover")
    {
        return SubscriptionKind::Trending;
    }
    if all.contains("/collection/") || all.contains("/playlist/") {
        return SubscriptionKind::Collection;
    }
    if lu.contains("/music/")
        || lu.contains("/sound/")
        || lk.contains("sound")
        || lk.contains("music")
        || lk.contains("audio")
        || ln.starts_with("sound_")
        || ln.starts_with("sound:")
        || ln.starts_with("music_")
    {
        return SubscriptionKind::Sound;
    }
    if lu.contains("/tag/")
        || lu.contains("/hashtag/")
        || lu.contains("/challenge/")
        || ln.starts_with('#')
        || lf.starts_with('#')
        || lk.contains("hashtag")
        || lk.contains("challenge")
        || lk.contains("tag")
    {
        return SubscriptionKind::Hashtag;
    }
    if lu.contains("/video/")
        || lu.contains("/photo/")
        || lk.contains("video")
        || lk.contains("single")
    {
        return SubscriptionKind::Video;
    }
    SubscriptionKind::User
}

fn normalize_legacy_subscription(row: &LegacySubscriptionRow) -> Option<NewSubscription> {
    let mut kind = row.kind;
    let mut name = row.name.trim().to_string();
    let url = row.url.trim().to_string();
    let folder = row.folder.clone().filter(|f| !f.trim().is_empty());

    // Handle hashtags / handles encoded in the name or folder prefix.
    if name.starts_with('#') {
        name = name.trim_start_matches('#').to_string();
        kind = SubscriptionKind::Hashtag;
    } else if name.starts_with('@') {
        name = name.trim_start_matches('@').to_string();
        if kind == SubscriptionKind::User {
            kind = SubscriptionKind::User;
        }
    }

    if name.is_empty() {
        if let Some(from_url) = derive_name_from_url(&url, kind) {
            name = from_url;
        } else if let Some(folder) = &folder {
            let trimmed = folder
                .trim_start_matches('@')
                .trim_start_matches('#')
                .trim();
            if !trimmed.is_empty() {
                name = trimmed.to_string();
                if let Some(inner) = folder.trim().strip_prefix('#') {
                    name = inner.to_string();
                    kind = SubscriptionKind::Hashtag;
                }
            }
        }
    }
    // For a hashtag with a URL name like "/tag/funny", derive from URL if still empty.
    if name.is_empty() {
        return None;
    }
    if kind == SubscriptionKind::Sound {
        if let Some(id) = extract_platform_id(&name).or_else(|| extract_platform_id(&url)) {
            name = id;
        }
    }
    if kind == SubscriptionKind::Hashtag {
        name = name.trim_start_matches('#').trim().to_string();
    }
    if kind == SubscriptionKind::Liked
        || kind == SubscriptionKind::Favorites
        || kind == SubscriptionKind::Trending
    {
        if name.is_empty() {
            name = kind.as_str().to_string();
        }
    }
    if name.chars().count() > 120 {
        name = name.chars().take(120).collect();
    }

    let mut canonical_url = url.clone();
    if canonical_url.is_empty() || !canonical_url.contains("tiktok") {
        canonical_url = match kind {
            SubscriptionKind::User => format!("https://www.tiktok.com/@{name}"),
            SubscriptionKind::Hashtag => format!("https://www.tiktok.com/tag/{name}"),
            SubscriptionKind::Sound => format!("https://www.tiktok.com/music/-{name}"),
            SubscriptionKind::Video if name.chars().all(|c| c.is_ascii_digit()) => {
                format!("https://www.tiktok.com/@_/video/{name}")
            }
            SubscriptionKind::Liked => format!("https://www.tiktok.com/@{name}/liked"),
            SubscriptionKind::Favorites => "https://www.tiktok.com/favorites".into(),
            SubscriptionKind::Trending => "https://www.tiktok.com/foryou".into(),
            _ => canonical_url,
        };
    }
    if canonical_url.is_empty() {
        return None;
    }

    let folder_name = folder
        .map(|f| safe_file_component(f.trim_matches('/'), 80))
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| paths::sanitize_folder_name(kind, &name));
    let title = if row.title.trim().is_empty() {
        store::default_subscription_title(kind, &name)
    } else {
        trim_title(&row.title, 160)
    };

    let mut metadata = serde_json::json!({});
    if let Some(obj) = metadata.as_object_mut() {
        if let Some(lu) = row.last_update {
            obj.insert("legacyLastUpdate".into(), serde_json::json!(lu));
        }
        if row.earliest_reached.is_some() {
            obj.insert(
                "legacyEarliestMediaReached".into(),
                serde_json::json!(row.earliest_reached),
            );
        }
    }

    Some(NewSubscription {
        kind,
        name,
        title: Some(title),
        url: canonical_url,
        folder_name: Some(folder_name),
        avatar_url: row.avatar.clone(),
        external_id: row.external_id.clone(),
        pinned: row.pinned,
        auto_update: row.auto_update,
        download_without_interruptions: row.uninterrupted,
        include_feed: row.include_feed.unwrap_or(kind == SubscriptionKind::User),
        include_liked: row.include_liked.unwrap_or(kind == SubscriptionKind::Liked),
        include_favorites: row
            .include_favorites
            .unwrap_or(kind == SubscriptionKind::Favorites),
        metadata,
        source: "import".into(),
        legacy_id: Some(row.legacy_id.clone()),
        legacy_raw: Some(canonical_json(&row.raw)),
    })
}

fn derive_name_from_url(url: &str, kind: SubscriptionKind) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    match kind {
        SubscriptionKind::User => segments
            .first()
            .and_then(|s| s.strip_prefix('@'))
            .map(str::to_string),
        SubscriptionKind::Hashtag => segments
            .get(1)
            .map(|s| s.trim_start_matches('#').to_string()),
        SubscriptionKind::Sound => segments
            .get(1)
            .and_then(|s| s.rsplit('-').next())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        SubscriptionKind::Collection => segments
            .get(2)
            .and_then(|s| s.rsplit('-').next())
            .map(str::to_string),
        SubscriptionKind::Video => segments.get(2).map(|s| s.to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// SQLite import
// ---------------------------------------------------------------------------

fn read_subscription_rows(src: &Connection, table: &str) -> Result<Vec<LegacySubscriptionRow>> {
    let columns = db::table_columns(src, table)?;
    let mapping = map_subscription_columns(&columns);
    let select = format!(
        "SELECT rowid AS \"__tikload_rowid\", * FROM {}",
        quote_ident(table)
    );
    let mut stmt = src.prepare(&select)?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let mut raw = Map::new();
        let rowid = row.get::<_, i64>(0).unwrap_or(0);
        for (i, col) in columns.iter().enumerate() {
            let val = row
                .get_ref(i + 1)
                .map(value_ref_to_json)
                .unwrap_or(Value::Null);
            raw.insert(col.clone(), val);
        }
        let raw_value = Value::Object(raw.clone());
        let get = |field: &str| -> Option<Value> {
            mapping
                .get(field)
                .and_then(|(col, _)| raw.get(col))
                .cloned()
        };
        let get_string = |field: &str| -> Option<String> {
            get(field)
                .map(|v| value_to_string(&v))
                .filter(|s| !s.trim().is_empty())
        };
        let include_liked = get("includeLiked").and_then(|v| value_to_bool(&v));
        let include_favorites = get("includeFavorites").and_then(|v| value_to_bool(&v));
        let include_feed = get("includeFeed").and_then(|v| value_to_bool(&v));
        let raw_kind = get_string("kind").unwrap_or_default();
        let name_raw = get_string("name").unwrap_or_default();
        let url = get_string("url").unwrap_or_default();
        let folder = get_string("folder");
        let title = get_string("title").unwrap_or_default();
        let kind = guess_kind(
            &raw_kind,
            &name_raw,
            &url,
            folder.as_deref(),
            include_liked,
            include_favorites,
        );
        let legacy_id = get_string("id").unwrap_or_else(|| format!("rowid:{rowid}"));
        let pinned = get("pinned")
            .and_then(|v| value_to_bool(&v))
            .unwrap_or(false);
        let auto_update = get("autoUpdate").and_then(|v| {
            // A numeric interval > 1 is not a boolean: treat any non-zero as enabled.
            match &v {
                Value::String(s) => {
                    let l = s.to_ascii_lowercase();
                    if l == "disabled" || l == "none" || l == "off" {
                        Some(false)
                    } else if l == "all" || l == "pinned" || l == "enabled" || l == "on" {
                        Some(true)
                    } else {
                        value_to_bool(&v)
                    }
                }
                _ => value_to_bool(&v),
            }
        });
        let earliest_reached = get("earliest").and_then(|v| parse_timestamp(&v));
        let fully_downloaded = get("fully").and_then(|v| value_to_bool(&v));
        let uninterrupted = get("uninterrupted")
            .and_then(|v| value_to_bool(&v))
            .unwrap_or(false);
        let last_update = get("lastUpdate").and_then(|v| parse_timestamp(&v));
        let row_out = LegacySubscriptionRow {
            legacy_id,
            name: name_raw,
            title,
            url,
            folder,
            avatar: get_string("avatar"),
            external_id: get_string("externalId"),
            pinned,
            auto_update,
            earliest_reached,
            fully_downloaded,
            uninterrupted,
            last_update,
            include_feed,
            include_liked,
            include_favorites,
            kind,
            raw: raw_value,
        };
        out.push(row_out);
    }
    Ok(out)
}

/// Merge a legacy subscription into the destination database. Returns the
/// destination id and whether it was newly added (`true`) or updated (`false`).
fn merge_subscription(
    dest: &Connection,
    new: &NewSubscription,
    legacy_fully: Option<bool>,
    legacy_earliest: Option<i64>,
    source: &str,
    our_schema: bool,
) -> Result<(String, bool)> {
    // Prefer matching an existing subscription by kind+name to avoid duplicates
    // when a user re-imports an updated export or a second backup.
    let existing = store::find_subscription_by_name(dest, new.kind, &new.name)?;
    if let Some(existing) = existing {
        let mut updated = existing.clone();
        // Update only portable metadata; keep local folder and download state.
        if updated.avatar_url.is_none() {
            updated.avatar_url = new.avatar_url.clone();
        }
        if updated.external_id.is_none() {
            updated.external_id = new.external_id.clone();
        }
        if new.pinned {
            updated.pinned = true;
        }
        if new.auto_update.is_some() {
            updated.auto_update = new.auto_update;
        }
        if new.download_without_interruptions {
            updated.download_without_interruptions = true;
        }
        if new.include_liked {
            updated.include_liked = true;
        }
        if new.include_favorites {
            updated.include_favorites = true;
        }
        if updated.source == "app" {
            updated.source = source.to_string();
        }
        if updated.legacy_id.is_none() {
            updated.legacy_id = new.legacy_id.clone();
        }
        // Merge our metadata keys with legacy markers, never dropping app values.
        if let (Some(dst), Some(src)) = (updated.metadata.as_object_mut(), new.metadata.as_object())
        {
            for (k, v) in src {
                dst.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        if legacy_earliest.is_some() && updated.earliest_media_reached.is_none() {
            updated.earliest_media_reached = legacy_earliest;
        }
        if let Some(fully) = legacy_fully {
            if fully && updated.fully_downloaded == false {
                // Only adopt the legacy "fully downloaded" hint when no rows exist yet
                // or the caller explicitly confirms it below via refresh.
                let known: i64 = dest.query_row(
                    "SELECT COUNT(*) FROM \"Media\" WHERE \"subscriptionId\" = ?1",
                    [&updated.id],
                    |r| r.get(0),
                )?;
                if known == 0 {
                    updated.fully_downloaded = true;
                }
            }
        }
        store::update_subscription(dest, &updated)?;
        return Ok((updated.id, false));
    }

    let id = stable_id("tk_", &[new.kind.as_str(), &new.name.to_ascii_lowercase()]);
    // Extremely unlikely collision with a different subscription: fall back to UUID.
    let existing_by_id = store::get_subscription(dest, &id)?;
    let id = if existing_by_id.is_some() {
        uuid::Uuid::new_v4().to_string()
    } else {
        id
    };
    let mut new = new.clone();
    new.source = source.to_string();
    let sub = store::insert_subscription_with_id(dest, &id, &new)?;
    if legacy_fully == Some(true) || legacy_earliest.is_some() || our_schema {
        let mut patched = sub.clone();
        if patched.earliest_media_reached.is_none() {
            patched.earliest_media_reached = legacy_earliest;
        }
        if legacy_fully == Some(true) {
            patched.fully_downloaded = true;
        }
        store::update_subscription(dest, &patched)?;
    }
    Ok((id, true))
}

fn import_sqlite(
    dest: &mut Connection,
    path: &Path,
    options: &ImportOptions,
    paths: &AppPaths,
    output_dir: &Path,
    preview_kind: ImportSourceKind,
    summary: &mut ImportSummary,
) -> Result<()> {
    let our_schema = preview_kind == ImportSourceKind::TikLoadBackup;
    if let (Ok(a), Ok(b)) = (
        std::fs::canonicalize(path),
        std::fs::canonicalize(&paths.db_path),
    ) {
        if a == b {
            bail!(
                "Выбранная база — это текущая база TikLoad. Для переноса используйте резервную копию или экспорт подписок."
            );
        }
    }
    let src = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("Не удалось открыть {}", path.display()))?;
    let tables = db::list_tables(&src)?;
    let subs_table = find_subscription_table(&tables);
    let media_table = find_media_table(&tables, subs_table.as_ref().map(|(n, _)| n.as_str()));
    let source_tag = if our_schema {
        "tikload_backup"
    } else {
        "tokkit_db"
    };

    let mut legacy_to_dest: HashMap<String, String> = HashMap::new();
    let mut imported_ids: Vec<String> = Vec::new();

    if let Some((table_name, _)) = &subs_table {
        if options.import_subscriptions {
            let rows = read_subscription_rows(&src, table_name)?;
            for row in &rows {
                let Some(new) = normalize_legacy_subscription(row) else {
                    summary.subscriptions_skipped += 1;
                    continue;
                };
                if new.name.is_empty() || new.url.is_empty() {
                    summary.subscriptions_skipped += 1;
                    continue;
                }
                match merge_subscription(
                    dest,
                    &new,
                    row.fully_downloaded,
                    row.earliest_reached,
                    source_tag,
                    our_schema,
                ) {
                    Ok((dest_id, added)) => {
                        legacy_to_dest.insert(row.legacy_id.clone(), dest_id.clone());
                        legacy_to_dest.insert(row.name.clone(), dest_id.clone());
                        if added {
                            summary.subscriptions_added += 1;
                        } else {
                            summary.subscriptions_updated += 1;
                        }
                        imported_ids.push(dest_id);
                    }
                    Err(e) => {
                        summary.subscriptions_skipped += 1;
                        push_warning(
                            summary,
                            format!("Не удалось импортировать подписку «{}»: {e}", new.name),
                        );
                    }
                }
            }
        }
    }

    // If the user only wants files linked, all existing subscriptions matching
    // legacy folders are handled by the folder pass below.
    let mut media_imported = 0i64;
    if options.import_media {
        if let Some((media_table_name, _)) = &media_table {
            let columns = db::table_columns(&src, media_table_name)?;
            let mapping = map_media_columns(&columns);
            let select = format!(
                "SELECT rowid AS \"__tikload_rowid\", * FROM {}",
                quote_ident(media_table_name)
            );
            let mut stmt = src.prepare(&select)?;
            let mut rows = stmt.query([])?;
            let tx = dest.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut skipped_subs: HashSet<String> = HashSet::new();
            while let Some(row) = rows.next()? {
                let mut raw_obj = Map::new();
                let rowid = row.get::<_, i64>(0).unwrap_or(0);
                for (i, col) in columns.iter().enumerate() {
                    let val = row
                        .get_ref(i + 1)
                        .map(value_ref_to_json)
                        .unwrap_or(Value::Null);
                    raw_obj.insert(col.clone(), val);
                }
                let raw_value = Value::Object(raw_obj.clone());
                let get = |field: &str| -> Option<Value> {
                    mapping
                        .get(field)
                        .and_then(|(col, _)| raw_obj.get(col))
                        .cloned()
                };
                let get_string = |field: &str| -> Option<String> {
                    get(field)
                        .map(|v| value_to_string(&v))
                        .filter(|s| !s.trim().is_empty())
                };

                let raw_sub_id = get_string("subId").unwrap_or_default();
                let dest_sub_id = legacy_to_dest
                    .get(&raw_sub_id)
                    .cloned()
                    .or_else(|| {
                        legacy_to_dest
                            .get(&raw_sub_id.to_ascii_lowercase())
                            .cloned()
                    })
                    .or_else(|| {
                        if legacy_to_dest.is_empty() {
                            None
                        } else {
                            Some(raw_sub_id.clone())
                        }
                    });
                let Some(dest_sub_id) = dest_sub_id
                    .filter(|id| store::get_subscription(&tx, id).ok().flatten().is_some())
                else {
                    if skipped_subs.insert(raw_sub_id.clone()) {
                        summary.media_skipped += 1;
                    }
                    continue;
                };
                if store::get_subscription(&tx, &dest_sub_id)?.is_none() {
                    continue;
                }

                let file_raw = get_string("filePath");
                let file_path = resolve_legacy_file(file_raw.as_deref(), path, options);
                let web_url = get_string("webUrl").unwrap_or_default();
                let description = get_string("description").unwrap_or_default();
                let platform_raw = get_string("platformId").unwrap_or_default();
                let platform_id = if platform_raw.chars().all(|c| c.is_ascii_digit())
                    && platform_raw.len() >= 15
                    && platform_raw.len() <= 28
                {
                    Some(platform_raw)
                } else {
                    None
                }
                .or_else(|| extract_platform_id(&web_url))
                .or_else(|| file_raw.as_deref().and_then(extract_platform_id))
                .or_else(|| {
                    file_path
                        .as_deref()
                        .and_then(|p| p.to_str())
                        .and_then(extract_platform_id)
                })
                .unwrap_or_else(|| stable_id("lg_", &[&dest_sub_id, &raw_value.to_string()]));
                let _ = rowid;

                // If the legacy URL is empty, still store a usable canonical link when possible.
                let web_url_final = if web_url.trim().is_empty() {
                    if platform_id.chars().all(|c| c.is_ascii_digit()) {
                        format!("https://www.tiktok.com/@_/video/{platform_id}")
                    } else {
                        String::new()
                    }
                } else {
                    web_url
                };
                let exists_now: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"platformId\" = ?2)",
                    params![dest_sub_id, platform_id],
                    |r| r.get::<_, i64>(0),
                )? != 0;
                let create_time = get("createTime").and_then(|v| parse_timestamp(&v));
                let author = get_string("authorName");
                let legacy_status = get_string("status").map(|s| MediaStatus::parse(&s));
                let status = if file_path.is_some() {
                    MediaStatus::Done
                } else if legacy_status == Some(MediaStatus::Skipped) {
                    MediaStatus::Skipped
                } else {
                    MediaStatus::Pending
                };
                store::insert_media_legacy(
                    &tx,
                    &dest_sub_id,
                    &platform_id,
                    &web_url_final,
                    &description,
                    author.as_deref(),
                    file_path
                        .as_deref()
                        .map(|p| p.to_string_lossy().to_string())
                        .as_deref(),
                    status,
                    create_time,
                    Some(source_tag),
                    Some(&canonical_json(&raw_value)),
                )?;
                if let Some(fp) = &file_path {
                    // Fill file size / downloaded timestamp for new rows.
                    let _ = tx.execute(
                        "UPDATE \"Media\" SET \"fileSize\" = COALESCE(\"fileSize\", ?3) WHERE \"subscriptionId\" = ?1 AND \"platformId\" = ?2",
                        params![dest_sub_id, platform_id, store::file_size_of(fp)],
                    );
                }
                if exists_now {
                    summary.media_updated += 1;
                } else {
                    summary.media_added += 1;
                }
                media_imported += 1;
            }
            drop(rows);
            drop(stmt);
            tx.commit()?;
        }
    }
    let _ = media_imported;

    // Historical compatibility: refresh fullyDownloaded only for subscriptions
    // that have media rows (the file-link pass keeps statuses accurate).
    if options.link_existing_files || options.adopt_files {
        let source_dir = options
            .source_dir
            .clone()
            .or_else(|| path.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| path.to_path_buf());
        let linked = link_existing_files(dest, &source_dir, &imported_ids, summary)?;
        summary.files_linked += linked;
        if options.adopt_files {
            adopt_legacy_files(dest, &source_dir, &imported_ids, output_dir, summary)?;
        }
    }

    if options.queue_sync {
        queue_imported_subscriptions(dest, &imported_ids)?;
    }

    // Recompute fullyDownloaded flags for all subscriptions touched here.
    let mut touched: Vec<String> = legacy_to_dest.values().cloned().collect();
    touched.sort();
    touched.dedup();
    for id in touched {
        let _ = store::refresh_fully_downloaded(dest, &id);
    }
    Ok(())
}

fn queue_imported_subscriptions(dest: &Connection, imported_ids: &[String]) -> Result<()> {
    let mut ids = imported_ids.to_vec();
    ids.sort();
    ids.dedup();
    for id in ids {
        if let Some(sub) = store::get_subscription(dest, &id)? {
            if crate::engine::Engine::ensure_kind_supported(sub.kind).is_ok() {
                let _ = store::enqueue_job(dest, Some(&id), None, JobKind::Sync, None, 30, 10);
            }
        }
    }
    Ok(())
}

fn push_warning(summary: &mut ImportSummary, message: String) {
    if summary.warnings.len() < 40 {
        summary.warnings.push(message);
    }
}

/// Resolve a file path stored in a legacy DB. Handles absolute paths, paths
/// relative to the legacy output folder, forward/back slashes and missing files.
fn resolve_legacy_file(
    raw: Option<&str>,
    db_path: &Path,
    options: &ImportOptions,
) -> Option<PathBuf> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let db_dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let source_dir = options.source_dir.as_deref().unwrap_or(db_dir);
    let normalized = raw.replace('\\', "/");
    let p = PathBuf::from(&normalized);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if p.is_absolute() {
        candidates.push(p.clone());
    } else {
        candidates.push(source_dir.join(&p));
        candidates.push(db_dir.join(&p));
    }
    // 4K Tokkit on another OS may have stored absolute paths with a different root.
    if normalized.contains('/') {
        if let Some(name) = normalized.rsplit('/').next() {
            candidates.push(source_dir.join(name));
            // Search one level deep for a folder with the same parent name.
            if let Some(parent_name) = normalized.trim_end_matches('/').rsplit('/').nth(1) {
                if let Ok(entries) = std::fs::read_dir(source_dir) {
                    for entry in entries.filter_map(|e| e.ok()) {
                        let dir = entry.path();
                        if dir.is_dir()
                            && dir
                                .file_name()
                                .and_then(|s| s.to_str())
                                .map(|s| s.eq_ignore_ascii_case(parent_name))
                                .unwrap_or(false)
                        {
                            candidates.push(dir.join(name));
                        }
                    }
                }
            }
        }
    }
    candidates
        .into_iter()
        .find(|c| c.is_file())
        .map(|c| std::fs::canonicalize(&c).unwrap_or(c))
}

fn is_media_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    MEDIA_EXTS.contains(&ext.as_str())
}

fn walk_media_files(root: &Path, depth: usize, out: &mut Vec<PathBuf>, counter: &mut usize) {
    if depth > MAX_WALK_DEPTH || *counter >= MAX_SCANNED_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if name.eq_ignore_ascii_case("cache")
                || name.eq_ignore_ascii_case("tools")
                || name.eq_ignore_ascii_case("backups")
                || name.eq_ignore_ascii_case("browser-profile")
            {
                continue;
            }
            walk_media_files(&path, depth + 1, out, counter);
        } else if file_type.is_file() && is_media_file(&path) {
            *counter += 1;
            out.push(path);
        }
        if *counter >= MAX_SCANNED_FILES {
            return;
        }
    }
}

/// Scan a 4K Tokkit output folder and link existing downloaded files to
/// imported media rows. Also indexes folders of imported subscriptions even
/// when the legacy media table couldn't be mapped.
fn link_existing_files(
    dest: &Connection,
    source_dir: &Path,
    imported_ids: &[String],
    summary: &mut ImportSummary,
) -> Result<i64> {
    if !source_dir.is_dir() {
        summary.warnings.push(format!(
            "Папка с файлами не найдена: {}. Существующие загрузки не связаны.",
            source_dir.display()
        ));
        return Ok(0);
    }
    let source_dir = std::fs::canonicalize(source_dir).unwrap_or_else(|_| source_dir.to_path_buf());
    let mut files = Vec::new();
    let mut counter = 0usize;
    walk_media_files(&source_dir, 0, &mut files, &mut counter);
    if counter >= MAX_SCANNED_FILES {
        summary.warnings.push(format!("Просмотрено {} файлов — достигнут лимит сканирования, часть файлов могла быть пропущена.", MAX_SCANNED_FILES));
    }
    let mut by_platform: HashMap<String, PathBuf> = HashMap::new();
    for file in &files {
        if let Some(id) = extract_platform_id(&file.to_string_lossy()) {
            by_platform.entry(id).or_insert_with(|| file.clone());
        }
    }

    let mut linked = 0i64;
    // 1) Link files to already imported/known media rows by TikTok id.
    // Include already "done" rows whose file is missing on disk: when the user
    // re-imports with a new folder (e.g. an external drive got a different
    // mount point or drive letter), those links are repaired in place. Existing
    // files that are still present are never touched.
    let candidates: Vec<(String, String, String, String, Option<String>)> = {
        let mut stmt = dest.prepare(
            "SELECT \"id\", \"subscriptionId\", \"platformId\", \"status\", \"filePath\" FROM \"Media\"",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let ts = db::now();
    for (media_id, sub_id, platform_id, status, current_path) in candidates {
        let current_exists = current_path
            .as_deref()
            .map(|p| Path::new(p).is_file())
            .unwrap_or(false);
        if status == "done" && current_exists {
            continue;
        }
        let Some(file) = by_platform.get(&platform_id) else {
            continue;
        };
        let new_path = file.to_string_lossy().to_string();
        if current_path.as_deref() == Some(new_path.as_str()) && current_exists {
            continue;
        }
        let size = store::file_size_of(file);
        let name = file
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("video.mp4")
            .to_string();
        let changed = dest.execute(
            "UPDATE \"Media\" SET \"filePath\" = ?2, \"fileName\" = ?3, \"fileSize\" = CASE WHEN ?4 > 0 THEN ?4 ELSE \"fileSize\" END,
                \"status\" = 'done', \"progress\" = 1, \"error\" = NULL, \"downloadedBytes\" = CASE WHEN ?4 > 0 THEN ?4 ELSE \"downloadedBytes\" END,
                \"downloadedAt\" = COALESCE(\"downloadedAt\", ?5), \"updatedAt\" = ?5
             WHERE \"id\" = ?1 AND (\"filePath\" IS NULL OR \"filePath\" <> ?2)",
            params![media_id, new_path, name, size, ts],
        )?;
        if changed > 0 {
            linked += 1;
            let _ = store::refresh_fully_downloaded(dest, &sub_id);
        }
    }

    // 2) Folder-level index: handles media tables that couldn't be mapped and
    //    subscriptions whose files exist but have no Media rows.
    let subs: Vec<Subscription> = {
        let views = store::list_subscriptions(dest, None, false)?;
        views
            .into_iter()
            .map(|v| v.subscription)
            .filter(|s| imported_ids.is_empty() || imported_ids.contains(&s.id))
            .collect()
    };
    for sub in subs {
        // Never re-index the destination output folder into unrelated existing subs when
        // importing an arbitrary JSON export; only folders that really exist under source_dir are used.
        let folder_path = find_folder_case_insensitive(&source_dir, &sub.folder_name);
        let Some(folder_path) = folder_path else {
            continue;
        };
        let mut sub_files = Vec::new();
        let mut sub_counter = 0usize;
        walk_media_files(&folder_path, 0, &mut sub_files, &mut sub_counter);
        let mut created = 0i64;
        for file in sub_files {
            let file_str = file.to_string_lossy().to_string();
            let platform_id = extract_platform_id(&file_str)
                .unwrap_or_else(|| stable_id("file_", &[&sub.id, &file_str]));
            let exists: bool = dest.query_row(
                "SELECT EXISTS(SELECT 1 FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"platformId\" = ?2)",
                params![sub.id, platform_id],
                |r| r.get::<_, i64>(0),
            )? != 0;
            if exists {
                // If the row exists but has no file yet, the first pass already linked it by id.
                continue;
            }
            let stem = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Видео")
                .to_string();
            let description = stem.replace('_', " ");
            let web_url = if platform_id.chars().all(|c| c.is_ascii_digit()) {
                format!("https://www.tiktok.com/@_/video/{platform_id}")
            } else {
                String::new()
            };
            store::insert_media_legacy(
                dest,
                &sub.id,
                &platform_id,
                &web_url,
                &description,
                None,
                Some(&file_str),
                MediaStatus::Done,
                None,
                Some("folder_scan"),
                None,
            )?;
            created += 1;
            linked += 1;
            summary.media_added += 1;
        }
        if created > 0 {
            let _ = store::refresh_fully_downloaded(dest, &sub.id);
        }
    }
    Ok(linked)
}

/// Move every linked legacy file of the imported subscriptions out of the old
/// 4K Tokkit storage and into TikLoad's configured output directory, renaming
/// files and subscription folders to TikLoad's standard layout.
/// Only files whose current path is inside `source_dir` are ever touched; files
/// that TikLoad downloaded itself (or files of other subscriptions) stay put.
fn adopt_legacy_files(
    dest: &Connection,
    source_dir: &Path,
    imported_ids: &[String],
    output_dir: &Path,
    summary: &mut ImportSummary,
) -> Result<()> {
    if !source_dir.is_dir() {
        summary.warnings.push(format!(
            "Папка с файлами 4K Tokkit не найдена: {}. Перемещение и переименование файлов пропущено.",
            source_dir.display()
        ));
        return Ok(());
    }
    let source_root =
        std::fs::canonicalize(source_dir).unwrap_or_else(|_| source_dir.to_path_buf());
    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("Не удалось создать папку загрузок {}", output_dir.display()))?;
    let output_root =
        std::fs::canonicalize(output_dir).unwrap_or_else(|_| output_dir.to_path_buf());

    let subs: Vec<Subscription> = {
        let views = store::list_subscriptions(dest, None, false)?;
        views
            .into_iter()
            .map(|v| v.subscription)
            .filter(|s| imported_ids.is_empty() || imported_ids.contains(&s.id))
            .collect()
    };

    let mut touched_parents: Vec<PathBuf> = Vec::new();
    let mut dest_folder_cache: HashMap<String, PathBuf> = HashMap::new();

    for mut sub in subs {
        // TikLoad standard folder for this subscription kind + name.
        let canonical_folder = paths::sanitize_folder_name(sub.kind, &sub.name);
        let dest_folder = output_root.join(&canonical_folder);
        if sub.folder_name != canonical_folder {
            sub.folder_name = canonical_folder;
            store::update_subscription(dest, &sub)?;
        }
        dest_folder_cache.insert(sub.id.clone(), dest_folder.clone());

        // Rows: id, platform id, description, creation time, current path.
        let rows: Vec<(String, String, String, Option<i64>, Option<String>)> = {
            let mut stmt = dest.prepare(
                "SELECT \"id\", \"platformId\", \"description\", \"createTime\", \"filePath\" FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"filePath\" IS NOT NULL",
            )?;
            let mapped = stmt.query_map([&sub.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
            mapped.filter_map(|r| r.ok()).collect()
        };

        for (media_id, platform_id, description, create_time, current_path) in rows {
            let Some(current_path) = current_path else {
                continue;
            };
            let src = PathBuf::from(&current_path);
            if !src.is_file() {
                continue;
            }
            let src_canon = std::fs::canonicalize(&src).unwrap_or_else(|_| src.clone());
            // Never touch files outside the legacy storage being imported.
            if !src_canon.starts_with(&source_root) {
                continue;
            }
            let Some(ext) = src
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
            else {
                continue;
            };
            if !MEDIA_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let stem = store::media_file_stem(create_time, &description, &platform_id);
            let desired = dest_folder.join(format!("{stem}.{ext}"));
            let desired_canon = std::fs::canonicalize(&desired).unwrap_or_else(|_| desired.clone());
            if src_canon == desired_canon {
                // Already adopted earlier: nothing to move.
                continue;
            }
            if let Some(parent) = dest_folder.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::create_dir_all(&dest_folder)
                .with_context(|| format!("Не удалось создать папку {}", dest_folder.display()))?;
            let final_path = unique_move_destination(&desired, &src_canon);
            match move_file(&src_canon, &final_path) {
                Ok(()) => {
                    let size = store::file_size_of(&final_path);
                    let file_name = final_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("video.mp4")
                        .to_string();
                    dest.execute(
                        "UPDATE \"Media\" SET \"filePath\" = ?2, \"fileName\" = ?3, \"fileSize\" = ?4, \"updatedAt\" = ?5 WHERE \"id\" = ?1",
                        params![media_id, final_path.to_string_lossy(), file_name, size, db::now()],
                    )?;
                    summary.files_moved += 1;
                    if let Some(parent) = src_canon.parent() {
                        touched_parents.push(parent.to_path_buf());
                    }
                }
                Err(err) => {
                    summary.files_failed += 1;
                    push_warning(
                        summary,
                        format!(
                            "Не удалось перенести файл «{}»: {err}. Он остался на прежнем месте.",
                            src.file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&current_path)
                        ),
                    );
                }
            }
        }
        let _ = store::refresh_fully_downloaded(dest, &sub.id);
    }

    // Remove now-empty legacy subscription folders (deepest first); never the
    // source root itself and never non-empty folders.
    touched_parents.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    touched_parents.dedup();
    for parent in touched_parents {
        let mut dir = parent;
        while dir != source_root && dir.starts_with(&source_root) {
            if std::fs::remove_dir(&dir).is_err() {
                break;
            }
            let Some(next) = dir.parent().map(|p| p.to_path_buf()) else {
                break;
            };
            dir = next;
        }
    }
    Ok(())
}

fn unique_move_destination(desired: &Path, src_canonical: &Path) -> PathBuf {
    let desired_canon = std::fs::canonicalize(desired).unwrap_or_else(|_| desired.to_path_buf());
    if desired_canon == src_canonical {
        return desired.to_path_buf();
    }
    if !desired.exists() {
        return desired.to_path_buf();
    }
    let parent = desired
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let stem = desired
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let ext = desired
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4");
    for n in 2..10_000u32 {
        let candidate = parent.join(format!("{stem}_{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    desired.to_path_buf()
}

/// Move a file across filesystems: try an atomic rename first, then fall back
/// to copy-to-temp + fsync-independent size check + rename + delete source.
fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            if !src.is_file() {
                return Err(rename_err);
            }
            let file_name = dst.file_name().and_then(|s| s.to_str()).unwrap_or("video");
            let temp = dst.with_file_name(format!(".{file_name}.{}.part", std::process::id()));
            let src_len = std::fs::metadata(src)?.len();
            if let Err(err) = std::fs::copy(src, &temp) {
                let _ = std::fs::remove_file(&temp);
                return Err(err);
            }
            let copied_len = std::fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
            if copied_len != src_len {
                let _ = std::fs::remove_file(&temp);
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("размер копии не совпадает с оригиналом ({copied_len} != {src_len})"),
                ));
            }
            if let Err(err) = std::fs::rename(&temp, dst) {
                let _ = std::fs::remove_file(&temp);
                return Err(err);
            }
            std::fs::remove_file(src)?;
            Ok(())
        }
    }
}

fn find_folder_case_insensitive(root: &Path, folder_name: &str) -> Option<PathBuf> {
    let direct = root.join(folder_name);
    if direct.is_dir() {
        return Some(direct);
    }
    let wanted = folder_name.to_lowercase();
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.filter_map(|e| e.ok()) {
        if entry.path().is_dir() && entry.file_name().to_string_lossy().to_lowercase() == wanted {
            return Some(entry.path());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// JSON / CSV import
// ---------------------------------------------------------------------------

fn extract_export_items(value: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = value.get("subscriptions").and_then(Value::as_array) {
        return Some(arr.clone());
    }
    if let Some(arr) = value
        .get("subscriptions")
        .and_then(Value::as_object)
        .and_then(|o| o.get("items"))
        .and_then(Value::as_array)
    {
        return Some(arr.clone());
    }
    if let Some(arr) = value.as_array() {
        // A bare list is accepted only when its entries look like subscriptions/objects.
        if arr.iter().all(|v| v.is_object() || v.is_string()) {
            return Some(arr.clone());
        }
    }
    if let Some(inner) = value
        .get("data")
        .and_then(|d| d.get("subscriptions"))
        .and_then(Value::as_array)
    {
        return Some(inner.clone());
    }
    None
}

fn json_get_any<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            if !v.is_null() {
                return Some(v);
            }
        }
        let norm = normalize_col(key);
        if let Some((_, v)) = obj.iter().find(|(k, _)| normalize_col(k) == norm) {
            if !v.is_null() {
                return Some(v);
            }
        }
    }
    None
}

fn subscription_from_json(item: &Value, source: &str) -> Option<NewSubscription> {
    if let Some(s) = item.as_str() {
        let parsed = crate::target::parse_target(s).ok()?;
        let mut new = NewSubscription::from_target(parsed);
        new.source = source.into();
        return Some(new);
    }
    let obj = item.as_object()?;
    let nested = obj.get("subscription").and_then(Value::as_object);
    let main = nested.unwrap_or(obj);
    let options = obj
        .get("options")
        .or_else(|| obj.get("settings"))
        .or_else(|| main.get("options"))
        .or_else(|| main.get("settings"))
        .and_then(Value::as_object);

    let lookup = |keys: &[&str]| -> Option<&Value> {
        json_get_any(main, keys)
            .or_else(|| options.and_then(|o| json_get_any(o, keys)))
            .or_else(|| json_get_any(obj, keys))
    };
    let string_of = |keys: &[&str]| -> Option<String> {
        lookup(keys)
            .map(value_to_string)
            .filter(|s| !s.trim().is_empty())
    };

    let raw_kind = string_of(&["type", "subscriptionType", "kind", "category", "feedType"])
        .unwrap_or_default();
    let name_raw = string_of(&[
        "name",
        "subscriptionName",
        "username",
        "userName",
        "query",
        "target",
        "value",
        "searchText",
        "handle",
        "nickname",
    ])
    .unwrap_or_default();
    let url = string_of(&["url", "link", "sourceUrl", "targetUrl"]).unwrap_or_default();
    let folder = string_of(&["folderName", "folder", "directory", "path", "outputFolder"]);
    let include_liked =
        lookup(&["includeLiked", "liked", "downloadLiked", "withLiked"]).and_then(value_to_bool);
    let include_favorites = lookup(&[
        "includeFavorites",
        "favorites",
        "downloadFavorites",
        "withFavorites",
    ])
    .and_then(value_to_bool);
    let include_feed =
        lookup(&["includeFeed", "feed", "downloadFeed", "withFeed"]).and_then(value_to_bool);
    let kind = guess_kind(
        &raw_kind,
        &name_raw,
        &url,
        folder.as_deref(),
        include_liked,
        include_favorites,
    );
    let mut row = LegacySubscriptionRow {
        legacy_id: string_of(&["id", "subscriptionId", "uuid"]).unwrap_or_default(),
        name: name_raw,
        title: string_of(&["title", "displayName", "fullName"]).unwrap_or_default(),
        url,
        folder,
        avatar: string_of(&["avatarUrl", "avatar", "photoUrl"]),
        external_id: string_of(&["externalId", "secUid", "userId"]),
        pinned: lookup(&["pinned", "isPinned"])
            .and_then(value_to_bool)
            .unwrap_or(false),
        auto_update: lookup(&[
            "autoUpdate",
            "automaticUpdate",
            "updateAutomatically",
            "updateEnabled",
        ])
        .and_then(value_to_bool),
        earliest_reached: lookup(&["earliestMediaReached", "earliestMedia", "earliest"])
            .and_then(parse_timestamp),
        fully_downloaded: lookup(&["fullyDownloaded", "isFullyDownloaded", "completed"])
            .and_then(value_to_bool),
        uninterrupted: lookup(&[
            "downloadWithoutInterruptions",
            "withoutInterruptions",
            "uninterrupted",
        ])
        .and_then(value_to_bool)
        .unwrap_or(false),
        last_update: lookup(&["lastUpdateTime", "lastUpdate", "lastCheckedAt", "updatedAt"])
            .and_then(parse_timestamp),
        include_feed,
        include_liked,
        include_favorites,
        kind,
        raw: item.clone(),
    };
    if row.legacy_id.is_empty() {
        row.legacy_id = format!("json:{}:{}", kind.as_str(), row.name);
    }
    let mut new = normalize_legacy_subscription(&row)?;
    new.source = source.into();
    Some(new)
}

fn map_csv_columns(headers: &[String]) -> HashMap<String, usize> {
    let aliases: &[(&str, &[&str])] = &[
        ("kind", &["type", "subscriptiontype", "kind", "category"]),
        (
            "name",
            &[
                "name",
                "subscriptionname",
                "username",
                "user",
                "query",
                "target",
                "value",
                "handle",
            ],
        ),
        ("title", &["title", "displayname", "fullname"]),
        ("url", &["url", "link", "targeturl", "sourceurl"]),
        ("folder", &["foldername", "folder", "directory", "path"]),
        ("pinned", &["pinned", "ispinned"]),
        (
            "uninterrupted",
            &[
                "downloadwithoutinterruptions",
                "uninterrupted",
                "withoutinterruptions",
            ],
        ),
        ("includeFeed", &["includefeed", "feed"]),
        ("includeLiked", &["includeliked", "liked"]),
        (
            "includeFavorites",
            &["includefavorites", "favorites", "favourites"],
        ),
    ];
    let cols: Vec<String> = headers.to_vec();
    map_columns(&cols, aliases)
        .into_iter()
        .map(|(f, (_, idx))| (f, idx))
        .collect()
}

fn import_json_or_csv(
    dest: &mut Connection,
    path: &Path,
    options: &ImportOptions,
    output_dir: &Path,
    source_kind: ImportSourceKind,
    summary: &mut ImportSummary,
) -> Result<()> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Не удалось прочитать {}", path.display()))?;
    let mut entries: Vec<Value> = Vec::new();
    let source_tag = if source_kind == ImportSourceKind::TikLoadJson {
        "tikload_export"
    } else {
        "tokkit_export"
    };

    if source_kind == ImportSourceKind::TokkitCsv {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(text.as_bytes());
        let headers = reader
            .headers()
            .map(|h| h.iter().map(|s| s.trim().to_string()).collect::<Vec<_>>())
            .unwrap_or_default();
        let mapping = map_csv_columns(&headers);
        let has_headers = !headers.is_empty() && !mapping.is_empty();
        for record in reader.records() {
            let record = match record {
                Ok(r) => r,
                Err(_) => continue,
            };
            if !has_headers {
                let target = record.get(0).unwrap_or("").trim();
                if !target.is_empty()
                    && !target.eq_ignore_ascii_case("name")
                    && !target.eq_ignore_ascii_case("url")
                {
                    entries.push(Value::String(target.to_string()));
                }
                continue;
            }
            let mut obj = Map::new();
            for (field, idx) in &mapping {
                if let Some(val) = record.get(*idx) {
                    if !val.trim().is_empty() {
                        obj.insert(field.clone(), Value::String(val.trim().to_string()));
                    }
                }
            }
            if obj.contains_key("name") || obj.contains_key("url") {
                entries.push(Value::Object(obj));
            }
        }
    } else {
        let value: Value = serde_json::from_str(&text).context("Некорректный JSON")?;
        entries = extract_export_items(&value).unwrap_or_default();
    }

    let tx = dest.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut imported_ids: Vec<String> = Vec::new();
    for item in &entries {
        let Some(new) = subscription_from_json(item, source_tag) else {
            summary.subscriptions_skipped += 1;
            continue;
        };
        if options.import_subscriptions {
            match merge_subscription(&tx, &new, None, None, source_tag, false) {
                Ok((id, added)) => {
                    if added {
                        summary.subscriptions_added += 1
                    } else {
                        summary.subscriptions_updated += 1
                    }
                    imported_ids.push(id);
                }
                Err(e) => {
                    summary.subscriptions_skipped += 1;
                    push_warning(
                        summary,
                        format!("Не удалось импортировать «{}»: {e}", new.name),
                    );
                }
            }
        }
    }
    tx.commit()?;

    if options.link_existing_files || options.adopt_files {
        let source_dir = options
            .source_dir
            .clone()
            .or_else(|| path.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let linked = link_existing_files(dest, &source_dir, &imported_ids, summary)?;
        summary.files_linked += linked;
        if options.adopt_files {
            adopt_legacy_files(dest, &source_dir, &imported_ids, output_dir, summary)?;
        }
    }
    if options.queue_sync {
        queue_imported_subscriptions(dest, &imported_ids)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn import_file(
    conn: &mut Connection,
    path: &Path,
    options: &ImportOptions,
    paths: &AppPaths,
    output_dir: &Path,
) -> Result<ImportSummary> {
    let started = Instant::now();
    let preview = inspect_file(path)?;
    if preview.source_kind == ImportSourceKind::Unknown {
        bail!("Формат файла не распознан");
    }
    if !preview.can_import {
        bail!("В файле не найдено данных для импорта");
    }
    let mut summary = ImportSummary {
        source_kind: preview.source_kind.clone(),
        ..Default::default()
    };
    match preview.source_kind {
        ImportSourceKind::TokkitSqlite | ImportSourceKind::TikLoadBackup => {
            import_sqlite(
                conn,
                path,
                options,
                paths,
                output_dir,
                preview.source_kind.clone(),
                &mut summary,
            )?;
        }
        ImportSourceKind::TokkitJson
        | ImportSourceKind::TikLoadJson
        | ImportSourceKind::TokkitCsv => {
            import_json_or_csv(
                conn,
                path,
                options,
                output_dir,
                preview.source_kind.clone(),
                &mut summary,
            )?;
        }
        ImportSourceKind::Unknown => unreachable!(),
    }
    summary.warnings.extend(
        preview
            .warnings
            .into_iter()
            .filter(|w| !w.contains("Исходные строки") && !w.contains("читается в гибком")),
    );
    summary.duration_ms = started.elapsed().as_millis() as i64;
    let _ = store::record_import_history(
        conn,
        &path.to_string_lossy(),
        &summary.source_kind.label_ru(),
        &summary,
    );
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Exports and backups
// ---------------------------------------------------------------------------

fn iso_time(ts: Option<i64>) -> String {
    ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| d.to_rfc3339())
        .unwrap_or_default()
}

fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Не удалось создать папку {}", parent.display()))?;
        }
    }
    Ok(())
}

/// Export subscriptions in a JSON structure compatible with TikLoad and
/// deliberately close to 4K Tokkit's export (a top-level `subscriptions` array
/// with camelCase fields and CK-style flags).
pub fn export_subscriptions_json(conn: &Connection, path: &Path) -> Result<ExportSummary> {
    ensure_parent(path)?;
    let views = store::list_subscriptions(conn, None, true)?;
    let subscriptions: Vec<Value> = views
        .iter()
        .map(|v| {
            let s = &v.subscription;
            serde_json::json!({
                "type": s.kind.as_str(),
                "name": s.name,
                "title": s.title,
                "url": s.url,
                "folderName": s.folder_name,
                "avatarUrl": s.avatar_url,
                "externalId": s.external_id,
                "pinned": s.pinned,
                "autoUpdate": s.auto_update,
                "downloadWithoutInterruptions": s.download_without_interruptions,
                "includeFeed": s.include_feed,
                "includeLiked": s.include_liked,
                "includeFavorites": s.include_favorites,
                "earliestMediaReached": s.earliest_media_reached,
                "fullyDownloaded": s.fully_downloaded,
                "lastMediaId": s.last_media_id,
                "lastUpdateTime": s.last_checked_at,
                "createdAt": s.created_at,
                "updatedAt": s.updated_at,
                "mediaCount": v.total,
                "downloadedCount": v.done,
            })
        })
        .collect();
    let root = serde_json::json!({
        "app": "TikLoad",
        "version": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "source": "TikLoad",
        "sourceSchema": "Subscriptions (4K Tokkit compatible subset)",
        "subscriptions": subscriptions,
    });
    let text = serde_json::to_string_pretty(&root)?;
    std::fs::write(path, text)
        .with_context(|| format!("Не удалось записать {}", path.display()))?;
    Ok(ExportSummary {
        subscriptions: views.len() as i64,
        media: 0,
        path: path.to_string_lossy().to_string(),
    })
}

/// Export subscriptions as CSV (the legacy 4K Tokkit export format).
pub fn export_subscriptions_csv(conn: &Connection, path: &Path) -> Result<ExportSummary> {
    ensure_parent(path)?;
    let views = store::list_subscriptions(conn, None, true)?;
    let mut writer = csv::WriterBuilder::new()
        .from_path(path)
        .with_context(|| format!("Не удалось создать {}", path.display()))?;
    writer.write_record([
        "type",
        "name",
        "title",
        "url",
        "folderName",
        "pinned",
        "downloadWithoutInterruptions",
        "includeFeed",
        "includeLiked",
        "includeFavorites",
        "fullyDownloaded",
        "createdAt",
    ])?;
    for view in &views {
        let s = &view.subscription;
        writer.write_record([
            s.kind.as_str(),
            s.name.as_str(),
            s.title.as_str(),
            s.url.as_str(),
            s.folder_name.as_str(),
            if s.pinned { "true" } else { "false" },
            if s.download_without_interruptions {
                "true"
            } else {
                "false"
            },
            if s.include_feed { "true" } else { "false" },
            if s.include_liked { "true" } else { "false" },
            if s.include_favorites { "true" } else { "false" },
            if s.fully_downloaded { "true" } else { "false" },
            &iso_time(Some(s.created_at)),
        ])?;
    }
    writer.flush()?;
    Ok(ExportSummary {
        subscriptions: views.len() as i64,
        media: 0,
        path: path.to_string_lossy().to_string(),
    })
}

/// Export library metadata to CSV: one row per media item.
pub fn export_library_csv(
    conn: &Connection,
    path: &Path,
    subscription_id: Option<&str>,
) -> Result<ExportSummary> {
    ensure_parent(path)?;
    let query = MediaQuery {
        subscription_id: subscription_id.map(str::to_string),
        sort: MediaSort::Newest,
        limit: 1_000_000,
        ..Default::default()
    };
    let items = store::list_media(conn, &query)?;
    let mut writer = csv::WriterBuilder::new()
        .from_path(path)
        .with_context(|| format!("Не удалось создать {}", path.display()))?;
    writer.write_record([
        "subscriptionType",
        "subscriptionName",
        "mediaId",
        "webUrl",
        "authorName",
        "description",
        "createdAt",
        "downloadedAt",
        "status",
        "resolution",
        "durationMs",
        "fileSize",
        "filePath",
        "hasWatermark",
        "watermarkRemoved",
        "favorite",
    ])?;
    for m in &items {
        writer.write_record([
            m.subscription_kind.map(|k| k.as_str()).unwrap_or(""),
            m.subscription_name.as_deref().unwrap_or(""),
            m.platform_id.as_str(),
            m.web_url.as_str(),
            m.author_name.as_deref().unwrap_or(""),
            m.description.as_str(),
            &iso_time(m.create_time),
            &iso_time(m.downloaded_at),
            m.status.as_str(),
            m.resolution.as_deref().unwrap_or(""),
            &m.duration_ms.map(|d| d.to_string()).unwrap_or_default(),
            &m.file_size.map(|s| s.to_string()).unwrap_or_default(),
            m.file_path.as_deref().unwrap_or(""),
            if m.has_watermark { "true" } else { "false" },
            if m.watermark_removed { "true" } else { "false" },
            if m.is_favorite { "true" } else { "false" },
        ])?;
    }
    writer.flush()?;
    Ok(ExportSummary {
        subscriptions: 0,
        media: items.len() as i64,
        path: path.to_string_lossy().to_string(),
    })
}

/// Create a consistent single-file SQLite snapshot of the whole database.
pub fn export_backup(conn: &Connection, path: &Path) -> Result<ExportSummary> {
    ensure_parent(path)?;
    if path.exists() {
        std::fs::remove_file(path)
            .with_context(|| format!("Не удалось перезаписать {}", path.display()))?;
    }
    let dest = path.to_string_lossy().to_string();
    conn.execute("VACUUM INTO ?1", params![dest])
        .with_context(|| format!("Не удалось создать резервную копию {}", path.display()))?;
    let subscriptions: i64 = conn
        .query_row("SELECT COUNT(*) FROM \"Subscriptions\"", [], |r| r.get(0))
        .unwrap_or(0);
    let media: i64 = conn
        .query_row("SELECT COUNT(*) FROM \"Media\"", [], |r| r.get(0))
        .unwrap_or(0);
    Ok(ExportSummary {
        subscriptions,
        media,
        path: path.to_string_lossy().to_string(),
    })
}
