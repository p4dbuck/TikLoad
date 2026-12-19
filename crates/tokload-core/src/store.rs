//! Repository layer: all SQL for subscriptions, media, queue, settings and stats.
//! Every public function takes a `&Connection` (or `&mut Connection` for
//! transactions) so callers can compose operations transactionally.

use crate::db::now;
use crate::models::*;
use crate::paths::sanitize_folder_name;
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use std::path::Path;
use uuid::Uuid;

const SUB_COLS: &str = "\"id\",\"type\",\"name\",\"title\",\"url\",\"folderName\",\"avatarUrl\",\"externalId\",\"pinned\",\"autoUpdate\",\"downloadWithoutInterruptions\",\"includeFeed\",\"includeLiked\",\"includeFavorites\",\"earliestMediaReached\",\"fullyDownloaded\",\"lastMediaId\",\"lastCheckedAt\",\"lastJobAt\",\"lastError\",\"metadataJson\",\"createdAt\",\"updatedAt\",\"source\",\"legacyId\",\"legacyRaw\"";

const MEDIA_COLS: &str = "m.\"id\", m.\"subscriptionId\", m.\"platformId\", m.\"type\", m.\"webUrl\", m.\"title\", m.\"description\", m.\"createTime\", m.\"authorId\", m.\"authorName\", m.\"authorNickname\", m.\"musicId\", m.\"musicTitle\", m.\"musicAuthor\", m.\"durationMs\", m.\"width\", m.\"height\", m.\"coverUrl\", m.\"coverPath\", m.\"filePath\", m.\"fileName\", m.\"fileSize\", m.\"resolution\", m.\"hasWatermark\", m.\"watermarkRemoved\", m.\"captionsSaved\", m.\"isFavorite\", m.\"status\", m.\"progress\", m.\"downloadedBytes\", m.\"totalBytes\", m.\"speedBps\", m.\"error\", m.\"metadataJson\", m.\"downloadedAt\", m.\"createdAt\", m.\"updatedAt\", COALESCE(s.\"name\", ''), COALESCE(s.\"title\", ''), COALESCE(s.\"type\", '')";

const QUEUE_COLS: &str = "q.\"id\", q.\"subscriptionId\", q.\"mediaId\", q.\"kind\", q.\"targetUrl\", q.\"priority\", q.\"state\", q.\"attempts\", q.\"maxAttempts\", q.\"workerId\", q.\"leaseUntil\", q.\"progress\", q.\"downloadedBytes\", q.\"totalBytes\", q.\"speedBps\", q.\"message\", q.\"error\", q.\"createdAt\", q.\"startedAt\", q.\"finishedAt\"";

fn json_text(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

fn parse_json(text: Option<String>) -> serde_json::Value {
    text.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

// ---------------------------------------------------------------------------
// Row mappers
// ---------------------------------------------------------------------------

fn subscription_from_row(row: &Row<'_>, offset: usize) -> rusqlite::Result<Subscription> {
    let kind_raw: String = row.get(offset + 1)?;
    let meta_raw: Option<String> = row.get(offset + 20)?;
    Ok(Subscription {
        id: row.get(offset)?,
        kind: SubscriptionKind::parse(&kind_raw).unwrap_or(SubscriptionKind::User),
        name: row.get(offset + 2)?,
        title: row.get(offset + 3)?,
        url: row.get(offset + 4)?,
        folder_name: row.get(offset + 5)?,
        avatar_url: row.get(offset + 6)?,
        external_id: row.get(offset + 7)?,
        pinned: row.get::<_, i64>(offset + 8)? != 0,
        auto_update: row.get::<_, Option<i64>>(offset + 9)?.map(|v| v != 0),
        download_without_interruptions: row.get::<_, i64>(offset + 10)? != 0,
        include_feed: row.get::<_, i64>(offset + 11)? != 0,
        include_liked: row.get::<_, i64>(offset + 12)? != 0,
        include_favorites: row.get::<_, i64>(offset + 13)? != 0,
        earliest_media_reached: row.get(offset + 14)?,
        fully_downloaded: row.get::<_, i64>(offset + 15)? != 0,
        last_media_id: row.get(offset + 16)?,
        last_checked_at: row.get(offset + 17)?,
        last_job_at: row.get(offset + 18)?,
        last_error: row.get(offset + 19)?,
        metadata: parse_json(meta_raw),
        created_at: row.get(offset + 21)?,
        updated_at: row.get(offset + 22)?,
        source: row.get(offset + 23)?,
        legacy_id: row.get(offset + 24)?,
        legacy_raw: row.get(offset + 25)?,
    })
}

fn media_from_row(row: &Row<'_>) -> rusqlite::Result<MediaItem> {
    let sub_kind_raw: String = row.get(39)?;
    Ok(MediaItem {
        id: row.get(0)?,
        subscription_id: row.get(1)?,
        platform_id: row.get(2)?,
        kind: row.get(3)?,
        web_url: row.get(4)?,
        title: row.get(5)?,
        description: row.get(6)?,
        create_time: row.get(7)?,
        author_id: row.get(8)?,
        author_name: row.get(9)?,
        author_nickname: row.get(10)?,
        music_id: row.get(11)?,
        music_title: row.get(12)?,
        music_author: row.get(13)?,
        duration_ms: row.get(14)?,
        width: row.get(15)?,
        height: row.get(16)?,
        cover_url: row.get(17)?,
        cover_path: row.get(18)?,
        file_path: row.get(19)?,
        file_name: row.get(20)?,
        file_size: row.get(21)?,
        resolution: row.get(22)?,
        has_watermark: row.get::<_, i64>(23)? != 0,
        watermark_removed: row.get::<_, i64>(24)? != 0,
        captions_saved: row.get::<_, i64>(25)? != 0,
        is_favorite: row.get::<_, i64>(26)? != 0,
        status: MediaStatus::parse(&row.get::<_, String>(27)?),
        progress: row.get(28)?,
        downloaded_bytes: row.get(29)?,
        total_bytes: row.get(30)?,
        speed_bps: row.get(31)?,
        error: row.get(32)?,
        metadata: parse_json(row.get(33)?),
        downloaded_at: row.get(34)?,
        created_at: row.get(35)?,
        updated_at: row.get(36)?,
        subscription_name: non_empty(row.get(37)?),
        subscription_title: non_empty(row.get(38)?),
        subscription_kind: SubscriptionKind::parse(&sub_kind_raw),
    })
}

fn non_empty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

fn queue_from_row(row: &Row<'_>) -> rusqlite::Result<QueueJob> {
    let kind_raw: String = row.get(3)?;
    let state_raw: String = row.get(6)?;
    let sub_kind_raw: Option<String> = row.get(24)?;
    Ok(QueueJob {
        id: row.get(0)?,
        subscription_id: row.get(1)?,
        media_id: row.get(2)?,
        kind: JobKind::parse(&kind_raw),
        target_url: row.get(4)?,
        priority: row.get(5)?,
        state: JobState::parse(&state_raw),
        attempts: row.get(7)?,
        max_attempts: row.get(8)?,
        worker_id: row.get(9)?,
        lease_until: row.get(10)?,
        progress: row.get(11)?,
        downloaded_bytes: row.get(12)?,
        total_bytes: row.get(13)?,
        speed_bps: row.get(14)?,
        message: row.get(15)?,
        error: row.get(16)?,
        created_at: row.get(17)?,
        started_at: row.get(18)?,
        finished_at: row.get(19)?,
        display_title: row.get(20)?,
        subscription_name: row.get(21)?,
        subscription_kind: sub_kind_raw.as_deref().and_then(SubscriptionKind::parse),
        cover_url: row.get(22)?,
        file_path: row.get(23)?,
    })
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

pub fn load_settings(conn: &Connection, default_output_dir: &Path) -> Result<Settings> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT \"value\" FROM \"Settings\" WHERE \"key\" = 'app'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut settings = match raw {
        Some(text) => serde_json::from_str::<Settings>(&text).unwrap_or_default(),
        None => Settings::default(),
    };
    if settings.output_dir.as_os_str().is_empty() {
        settings.output_dir = default_output_dir.to_path_buf();
    }
    if let Some(parent) = settings.output_dir.parent() {
        if parent.as_os_str().is_empty() {
            settings.output_dir = default_output_dir.join(&settings.output_dir);
        }
    }
    Ok(settings.sanitized())
}

pub fn save_settings(conn: &Connection, settings: &Settings) -> Result<()> {
    let value = serde_json::to_string(settings)?;
    conn.execute(
        "INSERT INTO \"Settings\" (\"key\", \"value\", \"updatedAt\") VALUES ('app', ?1, ?2)
         ON CONFLICT(\"key\") DO UPDATE SET \"value\" = excluded.\"value\", \"updatedAt\" = excluded.\"updatedAt\"",
        params![value, now()],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Subscriptions
// ---------------------------------------------------------------------------

pub fn insert_subscription(conn: &Connection, new: &NewSubscription) -> Result<Subscription> {
    let id = Uuid::new_v4().to_string();
    insert_subscription_with_id(conn, &id, new)
}

pub fn insert_subscription_with_id(
    conn: &Connection,
    id: &str,
    new: &NewSubscription,
) -> Result<Subscription> {
    let ts = now();
    let folder = new
        .folder_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| sanitize_folder_name(new.kind, &new.name));
    let title = new
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_subscription_title(new.kind, &new.name));
    conn.execute(
        "INSERT INTO \"Subscriptions\" (
            \"id\",\"type\",\"name\",\"title\",\"url\",\"folderName\",\"avatarUrl\",\"externalId\",
            \"pinned\",\"autoUpdate\",\"downloadWithoutInterruptions\",\"includeFeed\",\"includeLiked\",\"includeFavorites\",
            \"fullyDownloaded\",\"metadataJson\",\"createdAt\",\"updatedAt\",\"source\",\"legacyId\",\"legacyRaw\"
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,0,?15,?16,?16,?17,?18,?19)",
        params![
            id,
            new.kind.as_str(),
            new.name,
            title,
            new.url,
            folder,
            new.avatar_url,
            new.external_id,
            new.pinned as i64,
            new.auto_update.map(|v| v as i64),
            new.download_without_interruptions as i64,
            new.include_feed as i64,
            new.include_liked as i64,
            new.include_favorites as i64,
            json_text(&new.metadata),
            ts,
            new.source,
            new.legacy_id,
            new.legacy_raw,
        ],
    )
    .with_context(|| format!("cannot insert subscription {}", new.name))?;
    get_subscription(conn, id)?.context("subscription disappeared after insert")
}

pub fn default_subscription_title(kind: SubscriptionKind, name: &str) -> String {
    match kind {
        SubscriptionKind::User => format!("@{name}"),
        SubscriptionKind::Hashtag => format!("#{name}"),
        SubscriptionKind::Sound => format!("Звук {name}"),
        SubscriptionKind::Video => format!("Видео {name}"),
        SubscriptionKind::Collection => format!("Подборка {name}"),
        SubscriptionKind::Liked => format!("Понравившиеся @{name}"),
        SubscriptionKind::Favorites => "Избранное".into(),
        SubscriptionKind::Trending => "Тренды TikTok".into(),
    }
}

pub fn get_subscription(conn: &Connection, id: &str) -> Result<Option<Subscription>> {
    let sql = format!("SELECT {SUB_COLS} FROM \"Subscriptions\" WHERE \"id\" = ?1");
    let sub = conn
        .query_row(&sql, [id], |r| subscription_from_row(r, 0))
        .optional()?;
    Ok(sub)
}

pub fn find_subscription_by_name(
    conn: &Connection,
    kind: SubscriptionKind,
    name: &str,
) -> Result<Option<Subscription>> {
    let sql = format!(
        "SELECT {SUB_COLS} FROM \"Subscriptions\" WHERE \"type\" = ?1 AND lower(\"name\") = lower(?2) LIMIT 1"
    );
    let sub = conn
        .query_row(&sql, params![kind.as_str(), name], |r| {
            subscription_from_row(r, 0)
        })
        .optional()?;
    Ok(sub)
}

pub fn list_subscriptions(
    conn: &Connection,
    search: Option<&str>,
    pinned_first: bool,
) -> Result<Vec<SubscriptionView>> {
    let search_pattern = search
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", escape_like(s)));
    let order = if pinned_first {
        "s.\"pinned\" DESC, s.\"createdAt\" DESC"
    } else {
        "s.\"createdAt\" DESC"
    };
    let where_clause = if search_pattern.is_some() {
        "WHERE s.\"name\" LIKE ?1 ESCAPE '\\' OR s.\"title\" LIKE ?1 ESCAPE '\\' OR s.\"folderName\" LIKE ?1 ESCAPE '\\'"
    } else {
        ""
    };
    let sql = format!(
        "SELECT {SUB_COLS},
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\") AS total,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'done') AS done,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'pending') AS pending,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'failed') AS failed,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" IN ('queued','downloading')) AS active,
            (SELECT COALESCE(SUM(m.\"fileSize\"), 0) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'done') AS sizeBytes,
            (SELECT MAX(m.\"createTime\") FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\") AS latestMediaAt
         FROM \"Subscriptions\" s
         {where_clause}
         ORDER BY {order}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let map_view = |row: &Row<'_>| -> rusqlite::Result<SubscriptionView> {
        let subscription = subscription_from_row(row, 0)?;
        Ok(SubscriptionView {
            subscription,
            total: row.get(26)?,
            done: row.get(27)?,
            pending: row.get(28)?,
            failed: row.get(29)?,
            active: row.get(30)?,
            size_bytes: row.get(31)?,
            latest_media_at: row.get(32)?,
        })
    };
    let views: Vec<SubscriptionView> = if let Some(pattern) = search_pattern {
        stmt.query_map([pattern], map_view)?
            .collect::<rusqlite::Result<_>>()?
    } else {
        stmt.query_map([], map_view)?
            .collect::<rusqlite::Result<_>>()?
    };
    Ok(views)
}

fn escape_like(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub fn subscription_view(conn: &Connection, id: &str) -> Result<Option<SubscriptionView>> {
    let sql = format!(
        "SELECT {SUB_COLS},
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\") AS total,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'done') AS done,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'pending') AS pending,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'failed') AS failed,
            (SELECT COUNT(*) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" IN ('queued','downloading')) AS active,
            (SELECT COALESCE(SUM(m.\"fileSize\"), 0) FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\" AND m.\"status\" = 'done') AS sizeBytes,
            (SELECT MAX(m.\"createTime\") FROM \"Media\" m WHERE m.\"subscriptionId\" = s.\"id\") AS latestMediaAt
         FROM \"Subscriptions\" s WHERE s.\"id\" = ?1"
    );
    let view = conn
        .query_row(&sql, [id], |row| {
            let subscription = subscription_from_row(row, 0)?;
            Ok(SubscriptionView {
                subscription,
                total: row.get(26)?,
                done: row.get(27)?,
                pending: row.get(28)?,
                failed: row.get(29)?,
                active: row.get(30)?,
                size_bytes: row.get(31)?,
                latest_media_at: row.get(32)?,
            })
        })
        .optional()?;
    Ok(view)
}

pub fn update_subscription(conn: &Connection, sub: &Subscription) -> Result<()> {
    conn.execute(
        "UPDATE \"Subscriptions\" SET
            \"type\"=?2, \"name\"=?3, \"title\"=?4, \"url\"=?5, \"folderName\"=?6, \"avatarUrl\"=?7, \"externalId\"=?8,
            \"pinned\"=?9, \"autoUpdate\"=?10, \"downloadWithoutInterruptions\"=?11, \"includeFeed\"=?12,
            \"includeLiked\"=?13, \"includeFavorites\"=?14, \"earliestMediaReached\"=?15, \"fullyDownloaded\"=?16,
            \"lastMediaId\"=?17, \"lastCheckedAt\"=?18, \"lastJobAt\"=?19, \"lastError\"=?20, \"metadataJson\"=?21,
            \"updatedAt\"=?22
         WHERE \"id\"=?1",
        params![
            sub.id,
            sub.kind.as_str(),
            sub.name,
            sub.title,
            sub.url,
            sub.folder_name,
            sub.avatar_url,
            sub.external_id,
            sub.pinned as i64,
            sub.auto_update.map(|v| v as i64),
            sub.download_without_interruptions as i64,
            sub.include_feed as i64,
            sub.include_liked as i64,
            sub.include_favorites as i64,
            sub.earliest_media_reached,
            sub.fully_downloaded as i64,
            sub.last_media_id,
            sub.last_checked_at,
            sub.last_job_at,
            sub.last_error,
            json_text(&sub.metadata),
            now(),
        ],
    )?;
    Ok(())
}

/// Update only bookkeeping fields after a sync job, re-reading the row so
/// concurrent flag changes made in the UI are preserved.
pub fn apply_sync_result(conn: &Connection, id: &str, result: &SyncBookkeeping) -> Result<()> {
    conn.execute(
        "UPDATE \"Subscriptions\" SET
            \"title\" = CASE WHEN ?2 IS NOT NULL AND ?2 <> '' THEN ?2 ELSE \"title\" END,
            \"avatarUrl\" = COALESCE(?3, \"avatarUrl\"),
            \"externalId\" = COALESCE(?4, \"externalId\"),
            \"earliestMediaReached\" = ?5,
            \"fullyDownloaded\" = ?6,
            \"lastMediaId\" = COALESCE(?7, \"lastMediaId\"),
            \"lastCheckedAt\" = ?8,
            \"lastError\" = ?9,
            \"metadataJson\" = ?10,
            \"updatedAt\" = ?8
         WHERE \"id\" = ?1",
        params![
            id,
            result.title,
            result.avatar_url,
            result.external_id,
            result.earliest_media_reached,
            result.fully_downloaded as i64,
            result.last_media_id,
            result.checked_at,
            result.last_error,
            json_text(&result.metadata),
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct SyncBookkeeping {
    pub title: Option<String>,
    pub avatar_url: Option<String>,
    pub external_id: Option<String>,
    pub earliest_media_reached: Option<i64>,
    pub fully_downloaded: bool,
    pub last_media_id: Option<String>,
    pub checked_at: i64,
    pub last_error: Option<String>,
    pub metadata: serde_json::Value,
}

/// Recompute `fullyDownloaded` from media statuses. Returns true when every
/// known media row is done.
pub fn refresh_fully_downloaded(conn: &Connection, subscription_id: &str) -> Result<bool> {
    let outstanding: i64 = conn.query_row(
        "SELECT COUNT(*) FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"status\" NOT IN ('done','skipped')",
        [subscription_id],
        |r| r.get(0),
    )?;
    let fully = outstanding == 0;
    conn.execute(
        "UPDATE \"Subscriptions\" SET \"fullyDownloaded\" = ?2, \"updatedAt\" = ?3 WHERE \"id\" = ?1",
        params![subscription_id, fully as i64, now()],
    )?;
    Ok(fully)
}

pub fn set_subscription_error(conn: &Connection, id: &str, error: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE \"Subscriptions\" SET \"lastError\" = ?2, \"updatedAt\" = ?3 WHERE \"id\" = ?1",
        params![id, error, now()],
    )?;
    Ok(())
}

pub fn delete_subscription(conn: &Connection, id: &str) -> Result<Option<Subscription>> {
    let sub = get_subscription(conn, id)?;
    if sub.is_some() {
        conn.execute("DELETE FROM \"Subscriptions\" WHERE \"id\" = ?1", [id])?;
    }
    Ok(sub)
}

// ---------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------

pub fn get_media(conn: &Connection, id: &str) -> Result<Option<MediaItem>> {
    let sql = format!(
        "SELECT {MEDIA_COLS} FROM \"Media\" m LEFT JOIN \"Subscriptions\" s ON s.\"id\" = m.\"subscriptionId\" WHERE m.\"id\" = ?1"
    );
    Ok(conn.query_row(&sql, [id], media_from_row).optional()?)
}

pub fn find_media_by_platform(conn: &Connection, platform_id: &str) -> Result<Option<MediaItem>> {
    let sql = format!(
        "SELECT {MEDIA_COLS} FROM \"Media\" m LEFT JOIN \"Subscriptions\" s ON s.\"id\" = m.\"subscriptionId\" WHERE m.\"platformId\" = ?1 ORDER BY m.\"downloadedAt\" DESC LIMIT 1"
    );
    Ok(conn
        .query_row(&sql, [platform_id], media_from_row)
        .optional()?)
}

pub fn list_media(conn: &Connection, query: &MediaQuery) -> Result<Vec<MediaItem>> {
    let mut sql = format!(
        "SELECT {MEDIA_COLS} FROM \"Media\" m LEFT JOIN \"Subscriptions\" s ON s.\"id\" = m.\"subscriptionId\""
    );
    let mut clauses: Vec<String> = Vec::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(sub_id) = &query.subscription_id {
        if !sub_id.is_empty() {
            clauses.push("m.\"subscriptionId\" = ?".into());
            args.push(sub_id.clone().into());
        }
    }
    if let Some(status) = query.status {
        clauses.push("m.\"status\" = ?".into());
        args.push(status.as_str().to_string().into());
    }
    if let Some(kind) = &query.kind {
        if !kind.is_empty() {
            clauses.push("m.\"type\" = ?".into());
            args.push(kind.clone().into());
        }
    }
    if query.favorites_only {
        clauses.push("m.\"isFavorite\" = 1".into());
    }
    let search = query.search.trim();
    if !search.is_empty() {
        let pattern = format!("%{}%", escape_like(search));
        clauses.push(
            "(m.\"description\" LIKE ? ESCAPE '\\' OR m.\"title\" LIKE ? ESCAPE '\\' OR m.\"authorName\" LIKE ? ESCAPE '\\' OR m.\"platformId\" LIKE ? ESCAPE '\\' OR s.\"name\" LIKE ? ESCAPE '\\')"
                .into(),
        );
        for _ in 0..5 {
            args.push(pattern.clone().into());
        }
    }
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    let order = match query.sort {
        MediaSort::Newest => "m.\"createTime\" DESC, m.\"createdAt\" DESC",
        MediaSort::Oldest => "m.\"createTime\" ASC, m.\"createdAt\" ASC",
        MediaSort::RecentlyDownloaded => "m.\"downloadedAt\" DESC, m.\"updatedAt\" DESC",
        MediaSort::Largest => "m.\"fileSize\" DESC",
        MediaSort::DefaultOrder => {
            "CASE m.\"status\" WHEN 'downloading' THEN 0 WHEN 'queued' THEN 1 WHEN 'pending' THEN 2 ELSE 3 END, COALESCE(m.\"createTime\", m.\"createdAt\") DESC"
        }
    };
    sql.push_str(" ORDER BY ");
    sql.push_str(order);
    let limit = if query.limit <= 0 {
        300
    } else {
        query.limit.min(50_000)
    };
    sql.push_str(&format!(" LIMIT {} OFFSET {}", limit, query.offset.max(0)));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), media_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn count_media(conn: &Connection, subscription_id: Option<&str>) -> Result<i64> {
    let count = match subscription_id {
        Some(id) => conn.query_row(
            "SELECT COUNT(*) FROM \"Media\" WHERE \"subscriptionId\" = ?1",
            [id],
            |r| r.get(0),
        )?,
        None => conn.query_row("SELECT COUNT(*) FROM \"Media\"", [], |r| r.get(0))?,
    };
    Ok(count)
}

/// Insert or refresh metadata for a remote item. Download state of an existing
/// row is never overwritten.
pub fn upsert_remote_media(
    conn: &Connection,
    subscription_id: &str,
    remote: &RemoteMedia,
) -> Result<(MediaItem, bool)> {
    let existing_id: Option<String> = conn
        .query_row(
            "SELECT \"id\" FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"platformId\" = ?2",
            params![subscription_id, remote.platform_id],
            |r| r.get(0),
        )
        .optional()?;

    let title = truncate_chars(&remote.title, 120);
    let description = if remote.description.trim().is_empty() {
        remote.title.clone()
    } else {
        remote.description.clone()
    };
    let meta = json_text(&serde_json::json!({
        "stats": remote.stats,
        "coverUrl": remote.cover_url,
        "authorAvatar": remote.author_avatar,
    }));

    if let Some(id) = existing_id {
        conn.execute(
            "UPDATE \"Media\" SET
                \"type\" = ?2, \"webUrl\" = ?3, \"title\" = ?4, \"description\" = ?5, \"createTime\" = COALESCE(?6, \"createTime\"),
                \"authorId\" = COALESCE(?7, \"authorId\"), \"authorName\" = COALESCE(?8, \"authorName\"), \"authorNickname\" = COALESCE(?9, \"authorNickname\"),
                \"musicId\" = COALESCE(?10, \"musicId\"), \"musicTitle\" = COALESCE(?11, \"musicTitle\"), \"musicAuthor\" = COALESCE(?12, \"musicAuthor\"),
                \"durationMs\" = COALESCE(?13, \"durationMs\"), \"width\" = COALESCE(?14, \"width\"), \"height\" = COALESCE(?15, \"height\"),
                \"coverUrl\" = COALESCE(?16, \"coverUrl\"), \"resolution\" = COALESCE(?17, \"resolution\"),
                \"metadataJson\" = ?18, \"updatedAt\" = ?19
             WHERE \"id\" = ?1",
            params![
                id,
                remote.kind,
                remote.web_url,
                title,
                description,
                remote.create_time,
                remote.author_id,
                remote.author_name,
                remote.author_nickname,
                remote.music_id,
                remote.music_title,
                remote.music_author,
                remote.duration_ms,
                remote.width,
                remote.height,
                remote.cover_url,
                resolution_label(remote.width, remote.height),
                meta,
                now(),
            ],
        )?;
        Ok((get_media(conn, &id)?.context("media row missing")?, false))
    } else {
        let id = Uuid::new_v4().to_string();
        let ts = now();
        conn.execute(
            "INSERT INTO \"Media\" (
                \"id\",\"subscriptionId\",\"platformId\",\"type\",\"webUrl\",\"title\",\"description\",\"createTime\",
                \"authorId\",\"authorName\",\"authorNickname\",\"musicId\",\"musicTitle\",\"musicAuthor\",
                \"durationMs\",\"width\",\"height\",\"coverUrl\",\"resolution\",\"status\",\"metadataJson\",
                \"createdAt\",\"updatedAt\"
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,'pending',?20,?21,?21)",
            params![
                id,
                subscription_id,
                remote.platform_id,
                remote.kind,
                remote.web_url,
                title,
                description,
                remote.create_time,
                remote.author_id,
                remote.author_name,
                remote.author_nickname,
                remote.music_id,
                remote.music_title,
                remote.music_author,
                remote.duration_ms,
                remote.width,
                remote.height,
                remote.cover_url,
                resolution_label(remote.width, remote.height),
                meta,
                ts,
            ],
        )?;
        Ok((
            get_media(conn, &id)?.context("media row missing after insert")?,
            true,
        ))
    }
}

fn resolution_label(width: Option<i64>, height: Option<i64>) -> Option<String> {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w}x{h}")),
        (_, Some(h)) if h > 0 => Some(format!("{h}p")),
        _ => None,
    }
}

fn truncate_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        input.to_string()
    } else {
        let mut s: String = input.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

pub fn set_media_status(
    conn: &Connection,
    id: &str,
    status: MediaStatus,
    error: Option<&str>,
) -> Result<()> {
    let reset_progress = matches!(status, MediaStatus::Pending | MediaStatus::Queued);
    conn.execute(
        "UPDATE \"Media\" SET \"status\" = ?2, \"error\" = ?3, \"updatedAt\" = ?4,
            \"speedBps\" = CASE WHEN ?2 IN ('queued','pending','failed','done') THEN NULL ELSE \"speedBps\" END,
            \"progress\" = CASE WHEN ?5 = 1 THEN 0 ELSE \"progress\" END,
            \"downloadedBytes\" = CASE WHEN ?5 = 1 THEN 0 ELSE \"downloadedBytes\" END
         WHERE \"id\" = ?1",
        params![id, status.as_str(), error, now(), reset_progress as i64],
    )?;
    Ok(())
}

pub fn set_media_progress(
    conn: &Connection,
    id: &str,
    progress: f64,
    downloaded_bytes: i64,
    total_bytes: Option<i64>,
    speed_bps: Option<i64>,
) -> Result<()> {
    conn.execute(
        "UPDATE \"Media\" SET \"status\" = 'downloading', \"progress\" = ?2, \"downloadedBytes\" = ?3,
            \"totalBytes\" = COALESCE(?4, \"totalBytes\"), \"speedBps\" = ?5, \"error\" = NULL, \"updatedAt\" = ?6
         WHERE \"id\" = ?1",
        params![id, progress, downloaded_bytes, total_bytes, speed_bps, now()],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct DownloadCompletion {
    pub file_path: String,
    pub file_name: String,
    pub file_size: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_ms: Option<i64>,
    pub resolution: Option<String>,
    pub has_watermark: bool,
    pub cover_path: Option<String>,
    pub captions_saved: bool,
    pub description: Option<String>,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub author_nickname: Option<String>,
    pub create_time: Option<i64>,
    pub metadata: Option<serde_json::Value>,
}

pub fn complete_media(conn: &Connection, id: &str, done: &DownloadCompletion) -> Result<()> {
    let ts = now();
    conn.execute(
        "UPDATE \"Media\" SET
            \"status\" = 'done', \"progress\" = 1, \"error\" = NULL, \"speedBps\" = NULL,
            \"filePath\" = ?2, \"fileName\" = ?3, \"fileSize\" = ?4,
            \"width\" = COALESCE(?5, \"width\"), \"height\" = COALESCE(?6, \"height\"),
            \"durationMs\" = COALESCE(?7, \"durationMs\"), \"resolution\" = COALESCE(?8, \"resolution\"),
            \"hasWatermark\" = ?9, \"coverPath\" = COALESCE(?10, \"coverPath\"),
            \"captionsSaved\" = ?11,
            \"description\" = COALESCE(?12, \"description\"),
            \"authorId\" = COALESCE(?13, \"authorId\"), \"authorName\" = COALESCE(?14, \"authorName\"), \"authorNickname\" = COALESCE(?15, \"authorNickname\"),
            \"createTime\" = COALESCE(?16, \"createTime\"),
            \"metadataJson\" = COALESCE(?17, \"metadataJson\"),
            \"downloadedAt\" = ?18, \"updatedAt\" = ?18,
            \"downloadedBytes\" = ?4, \"totalBytes\" = ?4
         WHERE \"id\" = ?1",
        params![
            id,
            done.file_path,
            done.file_name,
            done.file_size,
            done.width,
            done.height,
            done.duration_ms,
            done.resolution,
            done.has_watermark as i64,
            done.cover_path,
            done.captions_saved as i64,
            done.description,
            done.author_id,
            done.author_name,
            done.author_nickname,
            done.create_time,
            done.metadata.as_ref().map(json_text),
            ts,
        ],
    )?;
    Ok(())
}

pub fn update_media_watermark(
    conn: &Connection,
    id: &str,
    file_path: &str,
    file_name: &str,
    file_size: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE \"Media\" SET \"filePath\" = ?2, \"fileName\" = ?3, \"fileSize\" = ?4,
            \"hasWatermark\" = 0, \"watermarkRemoved\" = 1, \"updatedAt\" = ?5 WHERE \"id\" = ?1",
        params![id, file_path, file_name, file_size, now()],
    )?;
    Ok(())
}

pub fn set_media_cover_path(conn: &Connection, id: &str, cover_path: &str) -> Result<()> {
    conn.execute(
        "UPDATE \"Media\" SET \"coverPath\" = ?2, \"updatedAt\" = ?3 WHERE \"id\" = ?1",
        params![id, cover_path, now()],
    )?;
    Ok(())
}

pub fn toggle_media_favorite(conn: &Connection, id: &str) -> Result<bool> {
    conn.execute(
        "UPDATE \"Media\" SET \"isFavorite\" = CASE WHEN \"isFavorite\" = 1 THEN 0 ELSE 1 END, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
        params![id, now()],
    )?;
    let value: bool = conn.query_row(
        "SELECT \"isFavorite\" FROM \"Media\" WHERE \"id\" = ?1",
        [id],
        |r| r.get::<_, i64>(0).map(|v| v != 0),
    )?;
    Ok(value)
}

pub fn delete_media(conn: &Connection, id: &str) -> Result<Option<MediaItem>> {
    let item = get_media(conn, id)?;
    if item.is_some() {
        conn.execute("DELETE FROM \"Media\" WHERE \"id\" = ?1", [id])?;
    }
    Ok(item)
}

/// Queue pending media of one subscription for download. Returns the number of
/// media rows that were newly queued. Existing queued/running downloads are
/// skipped, so this is safe to call repeatedly.
pub fn enqueue_pending_media(
    conn: &Connection,
    subscription_id: &str,
    limit: Option<usize>,
    priority: i64,
    max_attempts: i64,
) -> Result<usize> {
    let ts = now();
    let limit_sql = limit
        .map(|n| format!(" LIMIT {}", n.max(1)))
        .unwrap_or_default();
    let sql = format!(
        "SELECT \"id\" FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"status\" IN ('pending','failed')
         AND NOT EXISTS (SELECT 1 FROM \"DownloadQueue\" q WHERE q.\"mediaId\" = \"Media\".\"id\" AND q.\"kind\" = 'download' AND q.\"state\" IN ('queued','running'))
         ORDER BY COALESCE(\"createTime\", \"createdAt\") DESC{limit_sql}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let ids: Vec<String> = stmt
        .query_map([subscription_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);
    let mut count = 0usize;
    for id in ids {
        conn.execute(
            "UPDATE \"Media\" SET \"status\" = 'queued', \"error\" = NULL, \"progress\" = 0, \"downloadedBytes\" = 0,
                \"speedBps\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
            params![id, ts],
        )?;
        conn.execute(
            "INSERT INTO \"DownloadQueue\" (\"subscriptionId\",\"mediaId\",\"kind\",\"priority\",\"state\",\"maxAttempts\",\"createdAt\")
             VALUES (?1,?2,'download',?3,'queued',?4,?5)",
            params![subscription_id, id, priority, max_attempts, ts],
        )?;
        count += 1;
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Queue
// ---------------------------------------------------------------------------

pub fn enqueue_job(
    conn: &Connection,
    subscription_id: Option<&str>,
    media_id: Option<&str>,
    kind: JobKind,
    target_url: Option<&str>,
    priority: i64,
    max_attempts: i64,
) -> Result<i64> {
    let ts = now();
    // De-duplicate active jobs of the same kind for the same target.
    let existing: Option<i64> = match kind {
        JobKind::Sync => conn
            .query_row(
                "SELECT \"id\" FROM \"DownloadQueue\" WHERE \"kind\" = 'sync' AND \"subscriptionId\" = ?1 AND \"state\" IN ('queued','running') ORDER BY \"id\" LIMIT 1",
                params![subscription_id],
                |r| r.get(0),
            )
            .optional()?,
        JobKind::Download | JobKind::Watermark => conn
            .query_row(
                "SELECT \"id\" FROM \"DownloadQueue\" WHERE \"kind\" = ?1 AND \"mediaId\" = ?2 AND \"state\" IN ('queued','running') ORDER BY \"id\" LIMIT 1",
                params![kind.as_str(), media_id],
                |r| r.get(0),
            )
            .optional()?,
        JobKind::RefreshMeta => None,
    };
    if let Some(id) = existing {
        return Ok(id);
    }

    conn.execute(
        "INSERT INTO \"DownloadQueue\" (\"subscriptionId\",\"mediaId\",\"kind\",\"targetUrl\",\"priority\",\"state\",\"maxAttempts\",\"createdAt\")
         VALUES (?1,?2,?3,?4,?5,'queued',?6,?7)",
        params![subscription_id, media_id, kind.as_str(), target_url, priority, max_attempts, ts],
    )?;
    let job_id = conn.last_insert_rowid();
    match kind {
        JobKind::Download => {
            if let Some(mid) = media_id {
                conn.execute(
                    "UPDATE \"Media\" SET \"status\" = 'queued', \"error\" = NULL, \"progress\" = 0, \"downloadedBytes\" = 0, \"speedBps\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1 AND \"status\" <> 'downloading'",
                    params![mid, ts],
                )?;
            }
        }
        JobKind::Sync => {
            if let Some(sid) = subscription_id {
                conn.execute(
                    "UPDATE \"Subscriptions\" SET \"lastJobAt\" = ?2, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                    params![sid, ts],
                )?;
            }
        }
        _ => {}
    }
    Ok(job_id)
}

/// Atomically claim the highest-priority queued job.
///
/// The whole select → update → enrich sequence runs inside an explicit
/// `BEGIN IMMEDIATE` transaction. SQLite allows only one writer at a time, so
/// two workers can never observe the same `queued` row: the first commits it as
/// `running`, the second starts its transaction afterwards and picks the next
/// job. (`UPDATE ... RETURNING` was tried first, but implicit RETURNING
/// transactions are easy to leave uncommitted with some wrappers — e.g. when a
/// pooled connection performs follow-up updates — which caused duplicate
/// claims in live worker tests. The explicit transaction is boring and exact.)
pub fn claim_next_job(
    conn: &Connection,
    worker_id: &str,
    lease_secs: i64,
) -> Result<Option<QueueJob>> {
    // Cheap read-only fast path: idle workers polling an empty queue must not
    // open write transactions (that would create needless writer churn and
    // snapshot-upgrade contention for real jobs).
    let has_queued: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM \"DownloadQueue\" WHERE \"state\" = 'queued')",
        [],
        |r| r.get::<_, i64>(0),
    )? != 0;
    if !has_queued {
        return Ok(None);
    }
    let ts = now();
    let lease_until = ts + lease_secs;
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let outcome = (|| -> Result<Option<QueueJob>> {
        let next_id: Option<i64> = conn
            .query_row(
                "SELECT \"id\" FROM \"DownloadQueue\" WHERE \"state\" = 'queued' ORDER BY \"priority\" DESC, \"id\" ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = next_id else { return Ok(None) };
        let changed = conn.execute(
            "UPDATE \"DownloadQueue\" SET
                \"state\" = 'running', \"workerId\" = ?1, \"leaseUntil\" = ?2,
                \"startedAt\" = COALESCE(\"startedAt\", ?3), \"attempts\" = \"attempts\" + 1,
                \"speedBps\" = 0, \"error\" = NULL, \"finishedAt\" = NULL, \"message\" = NULL
             WHERE \"id\" = ?4 AND \"state\" = 'queued'",
            params![worker_id, lease_until, ts, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let job = get_job(conn, id)?.context("claimed job disappeared")?;
        // Mark associated media as downloading / clear old watermark errors.
        if let Some(mid) = &job.media_id {
            if job.kind == JobKind::Download {
                conn.execute(
                    "UPDATE \"Media\" SET \"status\" = 'downloading', \"progress\" = 0, \"error\" = NULL, \"downloadedBytes\" = 0, \"speedBps\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                    params![mid, ts],
                )?;
            } else if job.kind == JobKind::Watermark {
                conn.execute(
                    "UPDATE \"Media\" SET \"error\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                    params![mid, ts],
                )?;
            }
        }
        Ok(Some(job))
    })();
    match outcome {
        Ok(job) => {
            conn.execute_batch("COMMIT")?;
            Ok(job)
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

pub fn get_job(conn: &Connection, id: i64) -> Result<Option<QueueJob>> {
    let sql = format!(
        "SELECT {QUEUE_COLS},
            COALESCE(NULLIF(m.\"description\", ''), NULLIF(m.\"title\", ''), q.\"targetUrl\", ''),
            COALESCE(s.\"name\", ''),
            s.\"type\",
            m.\"coverUrl\",
            m.\"filePath\"
         FROM \"DownloadQueue\" q
         LEFT JOIN \"Media\" m ON m.\"id\" = q.\"mediaId\"
         LEFT JOIN \"Subscriptions\" s ON s.\"id\" = COALESCE(q.\"subscriptionId\", m.\"subscriptionId\")
         WHERE q.\"id\" = ?1"
    );
    Ok(conn.query_row(&sql, [id], queue_from_row).optional()?)
}

pub fn list_jobs(conn: &Connection, include_finished: bool, limit: i64) -> Result<Vec<QueueJob>> {
    let filter = if include_finished {
        ""
    } else {
        "WHERE q.\"state\" IN ('queued','running')"
    };
    let sql = format!(
        "SELECT {QUEUE_COLS},
            COALESCE(NULLIF(m.\"description\", ''), NULLIF(m.\"title\", ''), q.\"targetUrl\", ''),
            COALESCE(s.\"name\", ''),
            s.\"type\",
            m.\"coverUrl\",
            m.\"filePath\"
         FROM \"DownloadQueue\" q
         LEFT JOIN \"Media\" m ON m.\"id\" = q.\"mediaId\"
         LEFT JOIN \"Subscriptions\" s ON s.\"id\" = COALESCE(q.\"subscriptionId\", m.\"subscriptionId\")
         {filter}
         ORDER BY CASE q.\"state\" WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END,
                  q.\"priority\" DESC, q.\"id\" DESC
         LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([limit.max(1)], queue_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn queue_stats(conn: &Connection) -> Result<QueueStats> {
    let mut stats = QueueStats::default();
    let mut stmt =
        conn.prepare("SELECT \"state\", COUNT(*) FROM \"DownloadQueue\" GROUP BY \"state\"")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    for row in rows {
        let (state, count) = row?;
        match state.as_str() {
            "queued" => stats.queued = count,
            "running" => stats.running = count,
            "done" => stats.done = count,
            "failed" => stats.failed = count,
            "cancelled" => stats.cancelled = count,
            _ => {}
        }
    }
    stats.speed_bps = conn.query_row(
        "SELECT COALESCE(SUM(\"speedBps\"), 0) FROM \"DownloadQueue\" WHERE \"state\" = 'running'",
        [],
        |r| r.get(0),
    )?;
    Ok(stats)
}

pub fn set_job_progress(
    conn: &Connection,
    job_id: i64,
    progress: f64,
    downloaded_bytes: i64,
    total_bytes: Option<i64>,
    speed_bps: i64,
    message: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE \"DownloadQueue\" SET \"progress\" = ?2, \"downloadedBytes\" = ?3, \"totalBytes\" = COALESCE(?4, \"totalBytes\"),
            \"speedBps\" = ?5, \"message\" = COALESCE(?6, \"message\"), \"leaseUntil\" = \"leaseUntil\" WHERE \"id\" = ?1",
        params![job_id, progress, downloaded_bytes, total_bytes, speed_bps, message],
    )?;
    Ok(())
}

pub fn update_job_lease(
    conn: &Connection,
    job_id: i64,
    worker_id: &str,
    lease_until: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE \"DownloadQueue\" SET \"leaseUntil\" = ?3 WHERE \"id\" = ?1 AND \"state\" = 'running' AND \"workerId\" = ?2",
        params![job_id, worker_id, lease_until],
    )?;
    Ok(())
}

pub fn complete_job(conn: &Connection, job_id: i64, message: Option<&str>) -> Result<()> {
    let ts = now();
    conn.execute(
        "UPDATE \"DownloadQueue\" SET \"state\" = 'done', \"progress\" = 1, \"speedBps\" = 0, \"message\" = ?2,
            \"error\" = NULL, \"workerId\" = NULL, \"leaseUntil\" = NULL, \"finishedAt\" = ?3 WHERE \"id\" = ?1",
        params![job_id, message, ts],
    )?;
    Ok(())
}

/// Finish a job as failed. If `retryable` is true and attempts remain, the job
/// is put back into the queue instead and `true` is returned (meaning "will
/// retry"). Terminal failure returns false.
pub fn fail_job(conn: &Connection, job_id: i64, error: &str, retryable: bool) -> Result<bool> {
    let ts = now();
    let (attempts, max_attempts): (i64, i64) = conn.query_row(
        "SELECT \"attempts\", \"maxAttempts\" FROM \"DownloadQueue\" WHERE \"id\" = ?1",
        [job_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if retryable && attempts < max_attempts {
        conn.execute(
            "UPDATE \"DownloadQueue\" SET \"state\" = 'queued', \"workerId\" = NULL, \"leaseUntil\" = NULL, \"speedBps\" = 0,
                \"progress\" = 0, \"downloadedBytes\" = 0, \"error\" = ?2, \"finishedAt\" = NULL, \"message\" = 'Повтор после ошибки'
             WHERE \"id\" = ?1",
            params![job_id, error],
        )?;
        if let Some(mid) = job_media_id(conn, job_id)? {
            conn.execute(
                "UPDATE \"Media\" SET \"status\" = 'queued', \"error\" = ?2, \"updatedAt\" = ?3 WHERE \"id\" = ?1 AND \"status\" = 'downloading'",
                params![mid, error, ts],
            )?;
        }
        Ok(true)
    } else {
        conn.execute(
            "UPDATE \"DownloadQueue\" SET \"state\" = 'failed', \"speedBps\" = 0, \"error\" = ?2, \"workerId\" = NULL,
                \"leaseUntil\" = NULL, \"finishedAt\" = ?3 WHERE \"id\" = ?1",
            params![job_id, error, ts],
        )?;
        Ok(false)
    }
}

fn job_media_id(conn: &Connection, job_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT \"mediaId\" FROM \"DownloadQueue\" WHERE \"id\" = ?1",
            [job_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// Called once on engine startup (single-instance desktop): every job still in
/// `running` belonged to a previous process that is no longer alive, so its
/// lease is irrelevant and the job is returned to the queue immediately.
pub fn recover_running_jobs(conn: &Connection) -> Result<usize> {
    let ts = now();
    let sql = "UPDATE \"DownloadQueue\" SET \"state\" = 'queued', \"workerId\" = NULL, \"leaseUntil\" = NULL, \"speedBps\" = 0,
        \"progress\" = 0, \"downloadedBytes\" = 0, \"finishedAt\" = NULL, \"message\" = 'Восстановлено после перезапуска'
        WHERE \"state\" = 'running'
        RETURNING \"mediaId\", \"subscriptionId\", \"kind\"";
    recover_jobs_with_sql(conn, sql, [], ts)
}

/// Called periodically by the scheduler: recover jobs whose worker heartbeat
/// stopped renewing the lease. Safe to use with several consumers of one DB.
pub fn recover_expired_leases(conn: &Connection) -> Result<usize> {
    let ts = now();
    let sql = "UPDATE \"DownloadQueue\" SET \"state\" = 'queued', \"workerId\" = NULL, \"leaseUntil\" = NULL, \"speedBps\" = 0,
        \"progress\" = 0, \"downloadedBytes\" = 0, \"finishedAt\" = NULL, \"message\" = 'Восстановлено после перезапуска'
        WHERE \"state\" = 'running' AND (\"leaseUntil\" IS NULL OR \"leaseUntil\" < ?1)
        RETURNING \"mediaId\", \"subscriptionId\", \"kind\"";
    recover_jobs_with_sql(conn, sql, [ts], ts)
}

fn recover_jobs_with_sql<P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    ts: i64,
) -> Result<usize> {
    let rows: Vec<(Option<String>, Option<String>, String)> = {
        let mut stmt = conn.prepare(sql)?;
        let mapped = stmt.query_map(params, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        mapped.collect::<rusqlite::Result<_>>()?
    };
    let count = rows.len();
    for (media_id, sub_id, kind) in rows {
        if let Some(mid) = media_id {
            if kind == "download" {
                conn.execute(
                    "UPDATE \"Media\" SET \"status\" = 'queued', \"speedBps\" = NULL, \"progress\" = 0, \"downloadedBytes\" = 0, \"updatedAt\" = ?2 WHERE \"id\" = ?1 AND \"status\" = 'downloading'",
                    params![mid, ts],
                )?;
            }
        } else if kind == "sync" {
            if let Some(sid) = sub_id {
                conn.execute(
                    "UPDATE \"Subscriptions\" SET \"lastError\" = 'Обновление было прервано. Повторите попытку.', \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                    params![sid, ts],
                )?;
            }
        }
    }
    // Media stuck in "downloading" without a running job (e.g. crash between updates).
    conn.execute(
        "UPDATE \"Media\" SET \"status\" = 'queued', \"speedBps\" = NULL, \"progress\" = 0, \"downloadedBytes\" = 0
         WHERE \"status\" = 'downloading' AND EXISTS (SELECT 1 FROM \"DownloadQueue\" q WHERE q.\"mediaId\" = \"Media\".\"id\" AND q.\"kind\" = 'download' AND q.\"state\" = 'queued')",
        [],
    )?;
    Ok(count)
}

/// Reset jobs left "running" with no owner (same-process recovery is handled by
/// leases, this is used when explicitly restarting the queue).
pub fn release_worker_jobs(conn: &Connection, worker_prefix: &str) -> Result<usize> {
    let like = format!("{worker_prefix}%");
    let changed = conn.execute(
        "UPDATE \"DownloadQueue\" SET \"state\" = 'queued', \"workerId\" = NULL, \"leaseUntil\" = NULL, \"speedBps\" = 0, \"progress\" = 0
         WHERE \"state\" = 'running' AND \"workerId\" LIKE ?1",
        [like],
    )?;
    Ok(changed)
}

pub fn cancel_job(conn: &Connection, job_id: i64) -> Result<bool> {
    let Some(job) = get_job(conn, job_id)? else {
        return Ok(false);
    };
    if job.state != JobState::Queued {
        return Ok(false);
    }
    let ts = now();
    conn.execute(
        "UPDATE \"DownloadQueue\" SET \"state\" = 'cancelled', \"finishedAt\" = ?2, \"speedBps\" = 0, \"error\" = 'Отменено пользователем' WHERE \"id\" = ?1",
        params![job_id, ts],
    )?;
    if job.kind == JobKind::Download {
        if let Some(mid) = &job.media_id {
            conn.execute(
                "UPDATE \"Media\" SET \"status\" = 'pending', \"progress\" = 0, \"downloadedBytes\" = 0, \"speedBps\" = NULL, \"error\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1 AND \"status\" = 'queued'",
                params![mid, ts],
            )?;
        }
    }
    Ok(true)
}

pub fn retry_job(conn: &Connection, job_id: i64) -> Result<bool> {
    let Some(job) = get_job(conn, job_id)? else {
        return Ok(false);
    };
    if !matches!(job.state, JobState::Failed | JobState::Cancelled) {
        return Ok(false);
    }
    let ts = now();
    conn.execute(
        "UPDATE \"DownloadQueue\" SET \"state\" = 'queued', \"attempts\" = 0, \"error\" = NULL, \"progress\" = 0,
            \"downloadedBytes\" = 0, \"speedBps\" = 0, \"workerId\" = NULL, \"leaseUntil\" = NULL, \"finishedAt\" = NULL,
            \"message\" = 'Повтор' WHERE \"id\" = ?1",
        [job_id],
    )?;
    if job.kind == JobKind::Download {
        if let Some(mid) = &job.media_id {
            conn.execute(
                "UPDATE \"Media\" SET \"status\" = 'queued', \"error\" = NULL, \"progress\" = 0, \"downloadedBytes\" = 0, \"speedBps\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                params![mid, ts],
            )?;
        }
    }
    Ok(true)
}

pub fn clear_finished_jobs(conn: &Connection) -> Result<usize> {
    let n = conn.execute(
        "DELETE FROM \"DownloadQueue\" WHERE \"state\" IN ('done','failed','cancelled')",
        [],
    )?;
    Ok(n)
}

// ---------------------------------------------------------------------------
// Imports history / dashboard
// ---------------------------------------------------------------------------

pub fn record_import_history(
    conn: &Connection,
    source_path: &str,
    source_kind: &str,
    summary: &ImportSummary,
) -> Result<i64> {
    let json = serde_json::to_string(summary).unwrap_or_else(|_| "{}".into());
    conn.execute(
        "INSERT INTO \"ImportHistory\" (\"sourcePath\",\"sourceKind\",\"importedAt\",\"subscriptionsAdded\",\"subscriptionsUpdated\",\"mediaAdded\",\"filesLinked\",\"filesMoved\",\"summaryJson\")
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            source_path,
            source_kind,
            now(),
            summary.subscriptions_added,
            summary.subscriptions_updated,
            summary.media_added,
            summary.files_linked,
            summary.files_moved,
            json
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn list_import_history(conn: &Connection, limit: i64) -> Result<Vec<ImportHistoryEntry>> {
    let mut stmt = conn.prepare(
        "SELECT \"id\",\"sourcePath\",\"sourceKind\",\"importedAt\",\"subscriptionsAdded\",\"subscriptionsUpdated\",\"mediaAdded\",\"filesLinked\",\"filesMoved\",\"summaryJson\"
         FROM \"ImportHistory\" ORDER BY \"id\" DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit.max(1)], |r| {
        let summary_raw: String = r.get(9)?;
        Ok(ImportHistoryEntry {
            id: r.get(0)?,
            source_path: r.get(1)?,
            source_kind: r.get(2)?,
            imported_at: r.get(3)?,
            subscriptions_added: r.get(4)?,
            subscriptions_updated: r.get(5)?,
            media_added: r.get(6)?,
            files_linked: r.get(7)?,
            files_moved: r.get(8)?,
            summary: serde_json::from_str(&summary_raw).unwrap_or_else(|_| serde_json::json!({})),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn dashboard_stats(
    conn: &Connection,
    auto_update_mode: AutoUpdateMode,
) -> Result<DashboardStats> {
    let mut stats = DashboardStats {
        auto_update_mode,
        ..Default::default()
    };
    stats.subscriptions =
        conn.query_row("SELECT COUNT(*) FROM \"Subscriptions\"", [], |r| r.get(0))?;
    stats.pinned = conn.query_row(
        "SELECT COUNT(*) FROM \"Subscriptions\" WHERE \"pinned\" = 1",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare("SELECT \"status\", COUNT(*), COALESCE(SUM(\"fileSize\"), 0) FROM \"Media\" GROUP BY \"status\"")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (status, count, size) = row?;
        stats.media_total += count;
        match status.as_str() {
            "done" => {
                stats.media_done = count;
                stats.storage_bytes += size;
            }
            "pending" | "queued" | "downloading" => stats.media_pending += count,
            "failed" => stats.media_failed = count,
            _ => {}
        }
    }
    stats.last_checked_at = conn.query_row(
        "SELECT MAX(\"lastCheckedAt\") FROM \"Subscriptions\"",
        [],
        |r| r.get(0),
    )?;
    Ok(stats)
}

// ---------------------------------------------------------------------------
// Convenience helpers used by workers and tests
// ---------------------------------------------------------------------------

pub fn insert_media_legacy(
    conn: &Connection,
    subscription_id: &str,
    platform_id: &str,
    web_url: &str,
    description: &str,
    author_name: Option<&str>,
    file_path: Option<&str>,
    status: MediaStatus,
    create_time: Option<i64>,
    imported_from: Option<&str>,
    legacy_raw: Option<&str>,
) -> Result<Option<MediaItem>> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT \"id\" FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"platformId\" = ?2",
            params![subscription_id, platform_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        // Only fill a missing file path / pending status; never clobber app data.
        if let Some(path) = file_path {
            conn.execute(
                "UPDATE \"Media\" SET \"filePath\" = COALESCE(\"filePath\", ?2), \"fileName\" = COALESCE(\"fileName\", ?3),
                    \"status\" = CASE WHEN \"status\" IN ('pending','failed') THEN 'done' ELSE \"status\" END,
                    \"downloadedAt\" = COALESCE(\"downloadedAt\", ?4), \"updatedAt\" = ?4,
                    \"fileSize\" = COALESCE(\"fileSize\", CASE WHEN ?5 > 0 THEN ?5 ELSE NULL END),
                    \"error\" = CASE WHEN \"status\" IN ('pending','failed') THEN NULL ELSE \"error\" END
                 WHERE \"id\" = ?1",
                params![id, path, Path::new(path).file_name().and_then(|s| s.to_str()), now(), file_size_of(path)],
            )?;
        }
        return Ok(get_media(conn, &id)?);
    }
    let id = Uuid::new_v4().to_string();
    let ts = now();
    let size = file_path.map(file_size_of).filter(|s| *s > 0);
    let file_name = file_path
        .and_then(|p| Path::new(p).file_name().and_then(|s| s.to_str()))
        .map(|s| s.to_string());
    let title = truncate_chars(description, 120);
    conn.execute(
        "INSERT INTO \"Media\" (
            \"id\",\"subscriptionId\",\"platformId\",\"type\",\"webUrl\",\"title\",\"description\",\"createTime\",
            \"authorName\",\"filePath\",\"fileName\",\"fileSize\",\"status\",\"downloadedAt\",\"createdAt\",\"updatedAt\",
            \"importedFrom\",\"legacyRaw\"
         ) VALUES (?1,?2,?3,'video',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14,?15,?16)",
        params![
            id,
            subscription_id,
            platform_id,
            web_url,
            title,
            description,
            create_time,
            author_name,
            file_path,
            file_name,
            size,
            status.as_str(),
            if status == MediaStatus::Done { Some(ts) } else { None },
            ts,
            imported_from,
            legacy_raw,
        ],
    )?;
    Ok(get_media(conn, &id)?)
}

pub fn file_size_of(path: impl AsRef<Path>) -> i64 {
    std::fs::metadata(path.as_ref())
        .map(|m| m.len() as i64)
        .unwrap_or(0)
}

/// Build a readable, portable media file stem:
/// `YYYY-MM-DD_<caption slug>_<platformId>`.
pub fn media_file_stem(create_time: Option<i64>, description: &str, platform_id: &str) -> String {
    let date = create_time
        .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "undated".into());
    let mut slug = String::new();
    let mut last_sep = false;
    for ch in description.chars() {
        let valid = ch.is_alphanumeric();
        if valid {
            slug.push(ch);
            last_sep = false;
        } else if !last_sep && !slug.is_empty() {
            slug.push('_');
            last_sep = true;
        }
        if slug.chars().count() >= 40 {
            break;
        }
    }
    let slug = slug.trim_matches('_');
    let slug = if slug.is_empty() { "video" } else { slug };
    let id_part = crate::paths::safe_file_component(platform_id, 48);
    format!("{date}_{slug}_{id_part}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{init_schema, open_pool};

    fn test_conn() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let pool = open_pool(&path).unwrap();
        let mut conn = pool.get().unwrap();
        init_schema(&mut conn).unwrap();
        drop(conn);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        (dir, conn)
    }

    fn sample_new(kind: SubscriptionKind, name: &str) -> NewSubscription {
        NewSubscription {
            kind,
            name: name.into(),
            title: None,
            url: format!("https://www.tiktok.com/@{name}"),
            folder_name: None,
            avatar_url: None,
            external_id: None,
            pinned: false,
            auto_update: None,
            download_without_interruptions: false,
            include_feed: true,
            include_liked: false,
            include_favorites: false,
            metadata: serde_json::json!({}),
            source: "test".into(),
            legacy_id: None,
            legacy_raw: None,
        }
    }

    fn sample_remote(id: &str) -> RemoteMedia {
        RemoteMedia {
            platform_id: id.into(),
            kind: "video".into(),
            web_url: format!("https://www.tiktok.com/@test/video/{id}"),
            title: "A test clip".into(),
            description: "A test clip description".into(),
            create_time: Some(1_700_000_000),
            author_id: Some("1".into()),
            author_name: Some("test".into()),
            author_nickname: Some("Test".into()),
            duration_ms: Some(15_000),
            width: Some(720),
            height: Some(1280),
            cover_url: Some("https://example.com/cover.jpg".into()),
            stats: MediaStats::default(),
            ..Default::default()
        }
    }

    #[test]
    fn subscription_crud_and_counts() {
        let (_dir, conn) = test_conn();
        let sub =
            insert_subscription(&conn, &sample_new(SubscriptionKind::User, "tester")).unwrap();
        assert_eq!(sub.folder_name, "@tester");
        let (media, is_new) = upsert_remote_media(&conn, &sub.id, &sample_remote("1001")).unwrap();
        assert!(is_new);
        assert_eq!(media.status, MediaStatus::Pending);
        // Upsert again does not duplicate.
        let (_, is_new) = upsert_remote_media(&conn, &sub.id, &sample_remote("1001")).unwrap();
        assert!(!is_new);
        assert_eq!(count_media(&conn, Some(&sub.id)).unwrap(), 1);
        let view = subscription_view(&conn, &sub.id).unwrap().unwrap();
        assert_eq!(view.total, 1);
        assert_eq!(view.pending, 1);
        update_subscription(
            &conn,
            &Subscription {
                pinned: true,
                ..sub.clone()
            },
        )
        .unwrap();
        assert!(get_subscription(&conn, &sub.id).unwrap().unwrap().pinned);
    }

    #[test]
    fn queue_claim_is_atomic_and_deduplicates() {
        let (_dir, conn) = test_conn();
        let sub = insert_subscription(&conn, &sample_new(SubscriptionKind::User, "queue")).unwrap();
        let (media, _) = upsert_remote_media(&conn, &sub.id, &sample_remote("2002")).unwrap();
        let j1 = enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 3).unwrap();
        let j1_dup = enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 3).unwrap();
        assert_eq!(j1, j1_dup);
        let j2 = enqueue_job(
            &conn,
            Some(&sub.id),
            Some(&media.id),
            JobKind::Download,
            None,
            90,
            3,
        )
        .unwrap();
        let claimed1 = claim_next_job(&conn, "w1", 60).unwrap().unwrap();
        assert_eq!(claimed1.id, j1);
        let claimed2 = claim_next_job(&conn, "w2", 60).unwrap().unwrap();
        assert_eq!(claimed2.id, j2);
        assert_eq!(claimed2.attempts, 1);
        assert!(claim_next_job(&conn, "w3", 60).unwrap().is_none());
        complete_job(&conn, j1, None).unwrap();
        let stats = queue_stats(&conn).unwrap();
        assert_eq!(stats.running, 1);
        assert_eq!(stats.done, 1);
    }

    #[test]
    fn retry_requeues_until_max_attempts() {
        let (_dir, conn) = test_conn();
        let sub = insert_subscription(&conn, &sample_new(SubscriptionKind::User, "retry")).unwrap();
        let job = enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 2).unwrap();
        let claimed = claim_next_job(&conn, "w", 60).unwrap().unwrap();
        assert!(fail_job(&conn, claimed.id, "boom", true).unwrap());
        let claimed = claim_next_job(&conn, "w", 60).unwrap().unwrap();
        assert_eq!(claimed.attempts, 2);
        assert!(!fail_job(&conn, claimed.id, "boom again", true).unwrap());
        let job = get_job(&conn, job).unwrap().unwrap();
        assert_eq!(job.state, JobState::Failed);
    }

    #[test]
    fn cancel_and_retry_download_resets_media() {
        let (_dir, conn) = test_conn();
        let sub =
            insert_subscription(&conn, &sample_new(SubscriptionKind::User, "cancel")).unwrap();
        let (media, _) = upsert_remote_media(&conn, &sub.id, &sample_remote("3003")).unwrap();
        let job = enqueue_job(
            &conn,
            Some(&sub.id),
            Some(&media.id),
            JobKind::Download,
            None,
            90,
            3,
        )
        .unwrap();
        assert_eq!(
            get_media(&conn, &media.id).unwrap().unwrap().status,
            MediaStatus::Queued
        );
        assert!(cancel_job(&conn, job).unwrap());
        assert_eq!(
            get_media(&conn, &media.id).unwrap().unwrap().status,
            MediaStatus::Pending
        );
        assert!(retry_job(&conn, job).unwrap());
        assert_eq!(
            get_media(&conn, &media.id).unwrap().unwrap().status,
            MediaStatus::Queued
        );
    }

    #[test]
    fn settings_roundtrip() {
        let (_dir, conn) = test_conn();
        let mut settings = load_settings(&conn, Path::new("/tmp/default")).unwrap();
        assert_eq!(settings.output_dir, Path::new("/tmp/default"));
        settings.concurrent_workers = 7;
        settings.quality = Quality::P720;
        save_settings(&conn, &settings).unwrap();
        let loaded = load_settings(&conn, Path::new("/tmp/default")).unwrap();
        assert_eq!(loaded.concurrent_workers, 7);
        assert_eq!(loaded.quality, Quality::P720);
    }

    #[test]
    fn file_stem_is_portable() {
        let stem = media_file_stem(
            Some(1_700_000_000),
            "Привет, мир! / test?",
            "7717801318034787615",
        );
        assert!(stem.starts_with("2023-11-14_Привет_мир_test_"));
        assert!(stem.ends_with("7717801318034787615"));
        assert!(!stem.contains('/'));
        assert!(stem.chars().count() <= 80);
    }

    #[test]
    fn format_selection_quality() {
        assert_eq!(Quality::P720.max_height(), Some(720));
        assert_eq!(Quality::Best.max_height(), None);
    }
    #[test]
    fn startup_recovery_requeues_running_jobs_with_fresh_leases() {
        let (_dir, conn) = test_conn();
        let sub = insert_subscription(&conn, &sample_new(SubscriptionKind::User, "crash")).unwrap();
        let job = enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 3).unwrap();
        // A job claimed with a long lease simulates a process that died right after claiming.
        let claimed = claim_next_job(&conn, "w-old-0", 600).unwrap().unwrap();
        assert_eq!(claimed.id, job);
        assert_eq!(
            get_job(&conn, job).unwrap().unwrap().state,
            JobState::Running
        );
        // Expired-lease sweeper must NOT steal a live lease.
        assert_eq!(recover_expired_leases(&conn).unwrap(), 0);
        // Startup recovery requeues it immediately regardless of the old lease.
        assert_eq!(recover_running_jobs(&conn).unwrap(), 1);
        assert_eq!(
            get_job(&conn, job).unwrap().unwrap().state,
            JobState::Queued
        );
        let reclaimed = claim_next_job(&conn, "w-new-0", 600).unwrap().unwrap();
        assert_eq!(reclaimed.id, job);
        assert_eq!(reclaimed.attempts, 2);
    }

    #[test]
    fn expired_lease_is_recovered_by_sweeper() {
        let (_dir, conn) = test_conn();
        let sub =
            insert_subscription(&conn, &sample_new(SubscriptionKind::User, "expired")).unwrap();
        let job = enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 3).unwrap();
        // Negative lease means it is already expired at claim time.
        let claimed = claim_next_job(&conn, "w-dead-0", -10).unwrap().unwrap();
        assert_eq!(claimed.id, job);
        assert_eq!(recover_expired_leases(&conn).unwrap(), 1);
        assert_eq!(
            get_job(&conn, job).unwrap().unwrap().state,
            JobState::Queued
        );
    }
    #[test]
    fn concurrent_workers_claim_distinct_jobs() {
        // Regression test for duplicate claims in live worker runs: multiple
        // threads with *separate pooled connections* race to claim jobs.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claims.sqlite");
        let pool = crate::db::open_pool(&path).unwrap();
        {
            let mut conn = pool.get().unwrap();
            crate::db::init_schema(&mut conn).unwrap();
        }
        {
            let conn = pool.get().unwrap();
            for i in 0..12 {
                let sub = insert_subscription(
                    &conn,
                    &sample_new(SubscriptionKind::User, &format!("worker{i}")),
                )
                .unwrap();
                enqueue_job(&conn, Some(&sub.id), None, JobKind::Sync, None, 100, 3).unwrap();
            }
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(12));
        let mut handles = Vec::new();
        for i in 0..12 {
            let pool = pool.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                let conn = pool.get().unwrap();
                barrier.wait();
                claim_next_job(&conn, &format!("w-test-{i}"), 120)
                    .unwrap()
                    .map(|j| j.id)
            }));
        }
        let mut ids: Vec<i64> = handles
            .into_iter()
            .map(|h| h.join().unwrap().expect("each worker gets a job"))
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 12, "no job may be claimed twice");
        // Queue is drained: all jobs are running and none remain queued.
        let conn = pool.get().unwrap();
        let stats = queue_stats(&conn).unwrap();
        assert_eq!(stats.running, 12);
        assert_eq!(stats.queued, 0);
    }
}
