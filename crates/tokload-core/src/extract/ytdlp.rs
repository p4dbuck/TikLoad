//! yt-dlp integration: locating/installing the managed binary, flat playlist
//! enumeration (single videos, collections and fallbacks) and shared network
//! arguments used by the download worker.

use super::{clean_error, trim_title};
use crate::models::*;
use crate::paths::AppPaths;
use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Default)]
pub struct YtDlpNetwork {
    pub binary: PathBuf,
    pub proxy: Option<String>,
    pub cookies_file: Option<String>,
    pub cookies_browser: Option<String>,
    pub extra_args: Vec<String>,
}

impl YtDlpNetwork {
    pub fn from_settings(binary: PathBuf, settings: &Settings) -> Self {
        Self {
            binary,
            proxy: settings.proxy.clone().filter(|s| !s.trim().is_empty()),
            cookies_file: settings
                .cookies_file
                .clone()
                .filter(|s| !s.trim().is_empty()),
            cookies_browser: settings
                .cookies_browser
                .clone()
                .filter(|s| !s.trim().is_empty()),
            extra_args: Vec::new(),
        }
    }
}

/// Append proxy/cookie arguments to any yt-dlp command.
/// Prefer the managed TikTok account session over browser cookies, unless the
/// user configured an explicit cookies.txt file. Explicit file > account session > browser.
pub fn apply_account_cookies(net: &mut YtDlpNetwork, paths: &AppPaths) {
    if net.cookies_file.is_some() {
        return;
    }
    let managed = paths.account_cookies_file();
    if managed.is_file() {
        net.cookies_file = Some(managed.to_string_lossy().to_string());
    }
}

pub fn apply_network_args(cmd: &mut Command, net: &YtDlpNetwork) {
    if let Some(proxy) = &net.proxy {
        cmd.arg("--proxy").arg(proxy);
    }
    if let Some(cookies) = &net.cookies_file {
        cmd.arg("--cookies").arg(cookies);
    } else if let Some(browser) = &net.cookies_browser {
        cmd.arg("--cookies-from-browser").arg(browser);
    }
    for arg in &net.extra_args {
        cmd.arg(arg);
    }
}

pub fn asset_name() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => "yt-dlp_macos",
        ("windows", _) => "yt-dlp.exe",
        ("linux", "aarch64") => "yt-dlp_linux_aarch64",
        ("linux", "arm") => "yt-dlp_linux_armv7l",
        _ => "yt-dlp_linux",
    }
}

pub fn find_in_path(program: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        let mut v = vec![program.to_string()];
        for ext in pathext.split(';').filter(|e| !e.trim().is_empty()) {
            v.push(format!("{program}{}", ext.to_ascii_lowercase()));
        }
        v
    } else {
        vec![program.to_string()]
    };
    for dir in std::env::split_paths(&path_var) {
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Find a usable yt-dlp binary. Order: env var, explicit setting, managed copy, PATH.
pub fn locate_ytdlp(paths: &AppPaths, settings: &Settings) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("YT_DLP_PATH") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(custom) = settings
        .ytdlp_path
        .as_ref()
        .filter(|s| !s.trim().is_empty())
    {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    let managed = paths.managed_ytdlp();
    if managed.is_file() {
        return Some(managed);
    }
    find_in_path("yt-dlp")
}

/// Find ffmpeg: env var, explicit setting, managed copy, PATH.
pub fn locate_ffmpeg(paths: &AppPaths, settings: &Settings) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("FFMPEG_PATH") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(custom) = settings
        .ffmpeg_path
        .as_ref()
        .filter(|s| !s.trim().is_empty())
    {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    let managed = paths.managed_ffmpeg();
    if managed.is_file() {
        return Some(managed);
    }
    find_in_path("ffmpeg")
}

/// Download the latest official yt-dlp standalone build into the app's tools
/// directory. The file is written to a temporary name and atomically renamed.
pub async fn install_ytdlp(paths: &AppPaths, http: &reqwest::Client) -> Result<PathBuf> {
    std::fs::create_dir_all(&paths.tools_dir).with_context(|| {
        format!(
            "cannot create tools directory {}",
            paths.tools_dir.display()
        )
    })?;
    let asset = asset_name();
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    tracing::info!("downloading yt-dlp from {url}");
    let resp = http
        .get(&url)
        .header(
            reqwest::header::USER_AGENT,
            "TikLoad/0.1 (+https://github.com/tikload/tikload)",
        )
        .send()
        .await
        .context("не удалось подключиться к GitHub для загрузки yt-dlp")?;
    if !resp.status().is_success() {
        bail!(
            "GitHub вернул HTTP {} при загрузке yt-dlp",
            resp.status().as_u16()
        );
    }
    let bytes = resp.bytes().await.context("не удалось загрузить yt-dlp")?;
    if bytes.len() < 100_000 {
        bail!(
            "загруженный yt-dlp подозрительно мал ({} байт)",
            bytes.len()
        );
    }
    let target = paths.managed_ytdlp();
    let temp = target.with_extension("download");
    tokio::fs::write(&temp, &bytes)
        .await
        .with_context(|| format!("cannot write {}", temp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755)).await;
    }
    if target.exists() {
        let _ = tokio::fs::remove_file(&target).await;
    }
    tokio::fs::rename(&temp, &target)
        .await
        .with_context(|| format!("cannot move yt-dlp to {}", target.display()))?;
    // Verify that the binary actually starts.
    let output = Command::new(&target)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .await
        .context("не удалось запустить установленный yt-dlp")?;
    if !output.status.success() {
        let _ = tokio::fs::remove_file(&target).await;
        bail!(
            "установленный yt-dlp не запускается: {}",
            clean_error(&String::from_utf8_lossy(&output.stderr))
        );
    }
    Ok(target)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FfmpegArchiveKind {
    Zip,
    TarXz,
    Gz,
}

/// Official/static FFmpeg build URL for the current OS and CPU architecture.
fn ffmpeg_asset() -> Result<(&'static str, FfmpegArchiveKind)> {
    let url = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => (
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-winarm64-gpl.zip",
            FfmpegArchiveKind::Zip,
        ),
        ("windows", _) => (
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
            FfmpegArchiveKind::Zip,
        ),
        ("macos", "aarch64") => (
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffmpeg-darwin-arm64.gz",
            FfmpegArchiveKind::Gz,
        ),
        ("macos", _) => (
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffmpeg-darwin-x64.gz",
            FfmpegArchiveKind::Gz,
        ),
        ("linux", "aarch64") => (
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linuxarm64-gpl.tar.xz",
            FfmpegArchiveKind::TarXz,
        ),
        ("linux", _) => (
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz",
            FfmpegArchiveKind::TarXz,
        ),
        (os, arch) => bail!(
            "Автоматическая установка FFmpeg не поддерживается для {os}/{arch}. Установите FFmpeg вручную и укажите путь в настройках."
        ),
    };
    Ok(url)
}

fn find_file_recursive(root: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 6 || !root.is_dir() {
        return None;
    }
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(name))
                .unwrap_or(false)
            {
                return Some(path);
            }
        } else if path.is_dir() {
            dirs.push(path);
        }
    }
    for dir in dirs {
        if let Some(found) = find_file_recursive(&dir, name, depth + 1) {
            return Some(found);
        }
    }
    None
}

/// Download and install a standalone FFmpeg binary into the app's tools
/// directory. Uses the OS-bundled `tar`/`gunzip` (and PowerShell as a fallback
/// on Windows) so no extra native libraries are required.
pub async fn install_ffmpeg(paths: &AppPaths, http: &reqwest::Client) -> Result<PathBuf> {
    std::fs::create_dir_all(&paths.tools_dir).with_context(|| {
        format!(
            "cannot create tools directory {}",
            paths.tools_dir.display()
        )
    })?;
    let (url, archive_kind) = ffmpeg_asset()?;
    let safe_home = paths
        .temp_dir
        .join(format!("ffmpeg-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&safe_home);
    std::fs::create_dir_all(&safe_home)
        .with_context(|| format!("cannot create temporary directory {}", safe_home.display()))?;
    let archive = safe_home.join("ffmpeg-archive");
    let extract_dir = safe_home.join("extracted");
    let cleanup = |dir: &Path| {
        let _ = std::fs::remove_dir_all(dir);
    };

    tracing::info!("downloading FFmpeg from {url}");
    let resp = http
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            "TikLoad/0.1 (+https://github.com/tikload/tikload)",
        )
        .send()
        .await
        .context("не удалось подключиться к серверу загрузки FFmpeg")?;
    if !resp.status().is_success() {
        cleanup(&safe_home);
        bail!(
            "сервер загрузки FFmpeg вернул HTTP {}",
            resp.status().as_u16()
        );
    }
    {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;
        let mut stream = resp.bytes_stream();
        let mut file = tokio::fs::File::create(&archive)
            .await
            .with_context(|| format!("cannot write {}", archive.display()))?;
        let mut total = 0usize;
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                Err(err) => {
                    cleanup(&safe_home);
                    return Err(err).context("не удалось загрузить FFmpeg");
                }
            };
            total += chunk.len();
            if let Err(err) = file.write_all(&chunk).await {
                cleanup(&safe_home);
                return Err(err).with_context(|| format!("cannot write {}", archive.display()));
            }
        }
        let _ = file.flush().await;
        drop(file);
        if total < 100_000 {
            cleanup(&safe_home);
            bail!("загруженный архив FFmpeg подозрительно мал ({total} байт)");
        }
    }

    let extracted_bin = match archive_kind {
        FfmpegArchiveKind::Gz => {
            let out_path = safe_home.join(if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            });
            let out_file = std::fs::File::create(&out_path)
                .with_context(|| format!("cannot create {}", out_path.display()))?;
            let status = Command::new("gunzip")
                .arg("-c")
                .arg(&archive)
                .stdout(Stdio::from(out_file))
                .stderr(Stdio::null())
                .status()
                .await
                .context("не удалось запустить gunzip для распаковки FFmpeg")?;
            if !status.success() {
                cleanup(&safe_home);
                bail!("gunzip не смог распаковать архив FFmpeg");
            }
            out_path
        }
        FfmpegArchiveKind::Zip | FfmpegArchiveKind::TarXz => {
            tokio::fs::create_dir_all(&extract_dir)
                .await
                .with_context(|| format!("cannot create {}", extract_dir.display()))?;
            let status = Command::new("tar")
                .arg("-xf")
                .arg(&archive)
                .arg("-C")
                .arg(&extract_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let mut ok = matches!(status, Ok(s) if s.success());
            if !ok && cfg!(windows) && archive_kind == FfmpegArchiveKind::Zip {
                // Older Windows builds may lack tar.exe; PowerShell is always present.
                let ps = Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        "Expand-Archive -LiteralPath",
                    ])
                    .arg(&archive)
                    .arg("-DestinationPath")
                    .arg(&extract_dir)
                    .arg("-Force")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
                ok = matches!(ps, Ok(s) if s.success());
            }
            if !ok {
                cleanup(&safe_home);
                bail!("не удалось распаковать архив FFmpeg (tar/Expand-Archive)");
            }
            let wanted = AppPaths::ffmpeg_binary_name();
            match find_file_recursive(&extract_dir, wanted, 0) {
                Some(path) => path,
                None => {
                    cleanup(&safe_home);
                    bail!("в архиве FFmpeg не найден исполняемый файл {wanted}");
                }
            }
        }
    };

    let target = paths.managed_ffmpeg();
    let temp_target = target.with_extension("installing");
    if temp_target.exists() {
        let _ = tokio::fs::remove_file(&temp_target).await;
    }
    if tokio::fs::rename(&extracted_bin, &temp_target)
        .await
        .is_err()
    {
        tokio::fs::copy(&extracted_bin, &temp_target)
            .await
            .with_context(|| format!("cannot copy FFmpeg to {}", temp_target.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ =
            tokio::fs::set_permissions(&temp_target, std::fs::Permissions::from_mode(0o755)).await;
    }
    if target.exists() {
        let _ = tokio::fs::remove_file(&target).await;
    }
    tokio::fs::rename(&temp_target, &target)
        .await
        .with_context(|| format!("cannot move FFmpeg to {}", target.display()))?;
    cleanup(&safe_home);

    let output = Command::new(&target)
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => Ok(target),
        Ok(out) => {
            let _ = tokio::fs::remove_file(&target).await;
            bail!(
                "установленный FFmpeg не запускается: {}",
                clean_error(&String::from_utf8_lossy(&out.stderr))
            )
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&target).await;
            Err(err).context("не удалось запустить установленный FFmpeg")
        }
    }
}

/// Run `yt-dlp --flat-playlist --dump-single-json` and normalize the result.
pub async fn list_flat(
    net: &YtDlpNetwork,
    url: &str,
    limit: Option<usize>,
) -> Result<ExtractionResult> {
    let mut cmd = Command::new(&net.binary);
    cmd.arg("--ignore-config")
        .arg("--no-warnings")
        .arg("--no-color")
        .arg("--flat-playlist")
        .arg("--dump-single-json")
        .arg("--socket-timeout")
        .arg("20")
        .arg("--retries")
        .arg("3")
        .arg("--extractor-retries")
        .arg("2")
        .arg("--playlist-end")
        .arg(limit.map(|l| l.max(1)).unwrap_or(100_000).to_string());
    apply_network_args(&mut cmd, net);
    cmd.arg("--").arg(url);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = cmd.spawn().context("не удалось запустить yt-dlp")?;
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(300),
        child.wait_with_output(),
    )
    .await
    .map_err(|_| anyhow!("yt-dlp не ответил вовремя (таймаут 300 с)"))?
    .context("ошибка ожидания yt-dlp")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() && stdout.trim().is_empty() {
        bail!("{}", explain_ytdlp_error(&stderr, url));
    }
    let text = stdout.trim();
    if text.is_empty() {
        bail!("yt-dlp не вернул данных: {}", clean_error(&stderr));
    }
    let root: Value = serde_json::from_str(text)
        .with_context(|| format!("yt-dlp вернул неожиданный ответ: {}", clean_error(&stderr)))?;

    let is_playlist = root.get("_type").and_then(Value::as_str) == Some("playlist")
        || root.get("entries").map(Value::is_array).unwrap_or(false);

    if !is_playlist {
        let item = parse_flat_entry(&root, None)
            .ok_or_else(|| anyhow!("yt-dlp не смог разобрать видео"))?;
        let profile = RemoteProfile {
            title: item.author_nickname.clone(),
            avatar_url: None,
            external_id: None,
            nickname: item.author_nickname.clone(),
            bio: None,
        };
        return Ok(ExtractionResult {
            profile,
            items: vec![item],
            complete: true,
            provider: "yt-dlp".into(),
            warnings: Vec::new(),
        });
    }

    let raw_entries = root
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let raw_len = raw_entries.len();
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut skipped = 0usize;
    for entry in &raw_entries {
        if entry.is_null() {
            skipped += 1;
            continue;
        }
        if let Some(item) = parse_flat_entry(entry, None) {
            if seen.insert(item.platform_id.clone()) {
                items.push(item);
            }
        } else {
            skipped += 1;
        }
    }
    if items.is_empty() {
        let detail = clean_error(&stderr);
        bail!(
            "yt-dlp не нашёл доступных видео{}{}",
            if detail.is_empty() { "" } else { ": " },
            detail
        );
    }

    let first = &items[0];
    let top_title = root
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && !s.starts_with("MS4wLjAB"))
        .map(str::to_string);
    let top_id = root.get("id").and_then(|v| match v {
        Value::String(s) if s.starts_with("MS4wLjAB") => Some(s.clone()),
        _ => None,
    });
    let profile = RemoteProfile {
        title: first.author_nickname.clone().or(top_title),
        avatar_url: None,
        external_id: top_id,
        nickname: first.author_nickname.clone(),
        bio: None,
    };
    let mut warnings = Vec::new();
    if skipped > 0 {
        warnings.push(format!("yt-dlp пропустил {skipped} недоступных элементов"));
    }
    let complete = match limit {
        Some(l) => raw_len < l,
        None => true,
    };
    Ok(ExtractionResult {
        profile,
        items,
        complete,
        provider: "yt-dlp".into(),
        warnings,
    })
}

fn explain_ytdlp_error(stderr: &str, _url: &str) -> String {
    let raw = clean_error(stderr);
    let lower = raw.to_lowercase();
    if lower.contains("unsupported url") {
        format!("yt-dlp не поддерживает эту ссылку. {raw}")
    } else if lower.contains("private") || lower.contains("login") {
        format!(
            "Контент приватный или требует входа в аккаунт TikTok. Укажите cookies в настройках. ({raw})"
        )
    } else if lower.contains("no working app info") {
        format!("TikTok отклонил запрос списка видео. Повторите позже или обновите yt-dlp. ({raw})")
    } else if raw.is_empty() {
        "yt-dlp завершился с ошибкой без описания".into()
    } else {
        format!("yt-dlp: {raw}")
    }
}

fn parse_flat_entry(entry: &Value, fallback_handle: Option<&str>) -> Option<RemoteMedia> {
    let id = match &entry["id"] {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let uploader = entry
        .get("uploader")
        .and_then(Value::as_str)
        .or_else(|| entry.get("channel").and_then(Value::as_str))
        .or(fallback_handle)
        .map(str::to_string);
    let channel = entry
        .get("channel")
        .and_then(Value::as_str)
        .map(str::to_string);
    let description = entry
        .get("description")
        .and_then(Value::as_str)
        .or_else(|| entry.get("title").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let title = entry
        .get("title")
        .and_then(Value::as_str)
        .map(|s| trim_title(s, 120))
        .unwrap_or_default();
    let webpage = entry
        .get("webpage_url")
        .and_then(Value::as_str)
        .or_else(|| entry.get("url").and_then(Value::as_str))
        .filter(|u| u.starts_with("http") && u.contains("tiktok"))
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "https://www.tiktok.com/@{}/video/{id}",
                uploader.as_deref().unwrap_or("_")
            )
        });
    let create_time = entry
        .get("timestamp")
        .and_then(Value::as_i64)
        .or_else(|| entry.get("release_timestamp").and_then(Value::as_i64));
    let duration_ms = entry
        .get("duration")
        .and_then(Value::as_f64)
        .map(|d| (d * 1000.0) as i64);
    let cover = entry
        .get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .or_else(|| entry.get("thumbnail").and_then(Value::as_str))
        .map(str::to_string);
    let artists = entry.get("artists").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    });
    let track = entry
        .get("track")
        .and_then(Value::as_str)
        .map(str::to_string);
    let kind = if entry
        .get("image_post")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || entry.get("_type").and_then(Value::as_str) == Some("image")
    {
        "photo"
    } else {
        "video"
    };
    Some(RemoteMedia {
        platform_id: id,
        kind: kind.into(),
        web_url: webpage,
        title,
        description,
        create_time,
        author_id: entry.get("uploader_id").and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }),
        author_name: uploader,
        author_nickname: channel,
        author_avatar: None,
        music_id: None,
        music_title: track,
        music_author: artists,
        duration_ms,
        width: entry.get("width").and_then(Value::as_i64),
        height: entry.get("height").and_then(Value::as_i64),
        cover_url: cover,
        stats: MediaStats {
            views: entry.get("view_count").and_then(Value::as_i64).unwrap_or(0),
            likes: entry.get("like_count").and_then(Value::as_i64).unwrap_or(0),
            comments: entry
                .get("comment_count")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            shares: entry
                .get("repost_count")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            saves: entry.get("save_count").and_then(Value::as_i64).unwrap_or(0),
        },
        raw: Value::Null,
    })
}

/// Inspect a yt-dlp binary quickly.
pub async fn binary_version(binary: &Path) -> Result<String> {
    let output = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("cannot run {}", binary.display()))?;
    if !output.status.success() {
        bail!("{}", clean_error(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_flat_entry_fields() {
        let entry = serde_json::json!({
            "id": "7720662678464695583",
            "url": "https://www.tiktok.com/@tiktok/video/7720662678464695583",
            "title": "A title",
            "description": "Full description",
            "duration": 86,
            "timestamp": 1797606885,
            "thumbnails": [{"url": "https://small"}, {"url": "https://big"}],
            "uploader": "tiktok",
            "uploader_id": "107955",
            "channel": "TikTok",
            "track": "original sound",
            "artists": ["TikTok"],
            "view_count": 10,
            "like_count": 5
        });
        let m = parse_flat_entry(&entry, None).unwrap();
        assert_eq!(m.platform_id, "7720662678464695583");
        assert_eq!(m.duration_ms, Some(86_000));
        assert_eq!(m.cover_url.as_deref(), Some("https://big"));
        assert_eq!(m.author_name.as_deref(), Some("tiktok"));
        assert_eq!(m.music_author.as_deref(), Some("TikTok"));
        assert_eq!(m.stats.likes, 5);
        assert_eq!(m.stats.views, 10);
    }

    #[test]
    fn ffmpeg_asset_is_an_https_github_build() {
        let (url, kind) = ffmpeg_asset().unwrap();
        assert!(url.starts_with("https://github.com/"));
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", _) => assert_eq!(kind, FfmpegArchiveKind::Gz),
            ("windows", _) => assert_eq!(kind, FfmpegArchiveKind::Zip),
            _ => assert_eq!(kind, FfmpegArchiveKind::TarXz),
        }
    }

    #[test]
    fn managed_ffmpeg_honours_env_setting_and_tools_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_output(dir.path(), dir.path().join("out"));
        paths.ensure().unwrap();
        // Without any explicit/env override the managed binary is absent.
        if std::env::var_os("FFMPEG_PATH").is_none() && find_in_path("ffmpeg").is_none() {
            assert!(locate_ffmpeg(&paths, &Settings::default()).is_none());
        }
        let managed = paths.managed_ffmpeg();
        std::fs::write(&managed, b"stub").unwrap();
        let settings = Settings {
            ffmpeg_path: Some(dir.path().join("missing-custom").display().to_string()),
            ..Default::default()
        };
        if std::env::var_os("FFMPEG_PATH").is_none() {
            assert_eq!(
                locate_ffmpeg(&paths, &settings).as_deref(),
                Some(managed.as_path())
            );
        }
    }

    #[tokio::test]
    #[ignore = "downloads FFmpeg from GitHub (~25 MB) and executes it"]
    async fn installs_ffmpeg_into_managed_tools() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_output(dir.path(), dir.path().join("out"));
        paths.ensure().unwrap();
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .unwrap();
        let bin = install_ffmpeg(&paths, &http).await.unwrap();
        assert_eq!(bin, paths.managed_ffmpeg());
        let output = std::process::Command::new(&bin)
            .arg("-version")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("ffmpeg version"));
    }
}
