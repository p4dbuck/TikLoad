//! Media downloader built on yt-dlp. Runs one download per job, parses the
//! machine-readable progress template, saves the cover and normalizes all
//! metadata collected from the info JSON.

use crate::extract::ytdlp::{YtDlpNetwork, apply_network_args};
use crate::extract::{clean_error, trim_title};
use crate::models::*;
use crate::paths::AppPaths;
use crate::store::{self, DownloadCompletion};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const VIDEO_EXTS: [&str; 8] = ["mp4", "webm", "mov", "mkv", "m4v", "jpeg", "jpg", "png"];

#[derive(Debug, Clone, Default)]
pub struct ProgressUpdate {
    pub progress: f64,
    pub downloaded_bytes: i64,
    pub total_bytes: Option<i64>,
    pub speed_bps: i64,
}

#[derive(Debug, Clone)]
pub struct DownloadFailure {
    pub message: String,
    pub retryable: bool,
}

impl DownloadFailure {
    pub fn new(message: impl Into<String>, retryable: bool) -> Self {
        Self {
            message: message.into(),
            retryable,
        }
    }
}

impl std::fmt::Display for DownloadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DownloadFailure {}

/// Download one media item. `on_progress` is called from the async task for
/// every yt-dlp progress line, so it should only do cheap non-blocking work.
pub async fn download_media<F>(
    paths: &AppPaths,
    settings: &Settings,
    net: &YtDlpNetwork,
    http: &reqwest::Client,
    sub: &Subscription,
    media: &MediaItem,
    on_progress: F,
) -> std::result::Result<DownloadCompletion, DownloadFailure>
where
    F: Fn(ProgressUpdate) + Send + Sync,
{
    let folder = settings.output_dir.join(&sub.folder_name);
    tokio::fs::create_dir_all(&folder).await.map_err(|e| {
        DownloadFailure::new(
            format!("Не удалось создать папку {}: {e}", folder.display()),
            false,
        )
    })?;

    let stem = store::media_file_stem(media.create_time, media.display_title(), &media.platform_id);
    if settings.skip_existing {
        if let Some(existing) = find_existing_media(&folder, &stem) {
            let size = store::file_size_of(&existing);
            return Ok(DownloadCompletion {
                file_path: existing.to_string_lossy().to_string(),
                file_name: existing
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string(),
                file_size: size,
                width: media.width,
                height: media.height,
                duration_ms: media.duration_ms,
                resolution: media.resolution.clone(),
                has_watermark: media.has_watermark,
                cover_path: media.cover_path.clone(),
                captions_saved: !media.description.trim().is_empty() || !settings.save_captions,
                description: None,
                ..Default::default()
            });
        }
    }

    let template = format!(
        "{}/{}",
        folder.to_string_lossy().replace('\\', "/"),
        format!("{stem}.%(ext)s")
    );
    let mut cmd = Command::new(&net.binary);
    cmd.arg("--ignore-config")
        .arg("--no-warnings")
        .arg("--no-color")
        .arg("--newline")
        .arg("--no-playlist")
        .arg("--socket-timeout").arg("25")
        .arg("--retries").arg("3")
        .arg("--fragment-retries").arg("3")
        .arg("--retry-sleep").arg("2")
        .arg("--write-info-json")
        .arg("--progress-template")
        .arg("download:TIKLOAD %(progress._percent_str)s %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s")
        .arg("-o").arg(&template);
    if let Some(height) = settings.quality.max_height() {
        cmd.arg("-f").arg(format!("best[height<={height}]/best"));
    }
    if settings.save_captions {
        cmd.arg("--write-subs")
            .arg("--sub-langs")
            .arg("all")
            .arg("--sub-format")
            .arg("vtt/json3/best");
    }
    apply_network_args(&mut cmd, net);
    cmd.arg("--").arg(&media.web_url);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| DownloadFailure::new(format!("Не удалось запустить yt-dlp: {e}"), false))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_task = tokio::spawn(async move {
        let mut collected = String::new();
        if let Some(stderr) = stderr {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if collected.len() > 12_000 {
                    // Keep the tail only.
                    let cut = collected.len().saturating_sub(6_000);
                    collected = collected[cut..].to_string();
                }
                collected.push_str(&line);
                collected.push('\n');
            }
        }
        collected
    });

    if let Some(stdout) = stdout {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(rest) = line.strip_prefix("TIKLOAD ") {
                if let Some(update) = parse_progress(rest) {
                    on_progress(update);
                }
            }
        }
    }

    let status = tokio::time::timeout(Duration::from_secs(6 * 3600), child.wait())
        .await
        .map_err(|_| DownloadFailure::new("Загрузка превысила лимит времени (6 часов)", true))?
        .map_err(|e| DownloadFailure::new(format!("Ошибка ожидания yt-dlp: {e}"), true))?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let cleaned = clean_error(&stderr_text);
        let lower = cleaned.to_lowercase();
        let permanent = [
            "unsupported url",
            "private",
            "login",
            "not available",
            "404",
            "video unavailable",
            "no video formats",
            "requested format is not available",
            "account",
        ];
        let retryable = !permanent.iter().any(|p| lower.contains(p));
        let message = if cleaned.is_empty() {
            format!("yt-dlp завершился с кодом {}", status.code().unwrap_or(-1))
        } else {
            cleaned
        };
        return Err(DownloadFailure::new(message, retryable));
    }

    // Locate the downloaded media file.
    let media_path = find_existing_media(&folder, &stem).ok_or_else(|| {
        DownloadFailure::new(
            format!(
                "yt-dlp завершился успешно, но файл не найден в {}",
                folder.display()
            ),
            false,
        )
    })?;

    let info_path = folder.join(format!("{stem}.info.json"));
    let info: Value = tokio::fs::read(&info_path)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null);

    let file_size = store::file_size_of(&media_path);
    let width = info.get("width").and_then(Value::as_i64).or(media.width);
    let height = info.get("height").and_then(Value::as_i64).or(media.height);
    let duration_ms = info
        .get("duration")
        .and_then(Value::as_f64)
        .map(|d| (d * 1000.0) as i64)
        .or(media.duration_ms);
    let resolution = match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w}x{h}")),
        _ => media.resolution.clone(),
    };
    let format_note = info
        .get("format_note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let format_id = info
        .get("format_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let has_watermark = format_note.contains("watermark")
        || format_id.contains("watermark")
        || format_id == "download";
    let description = info
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty());
    let author_name = info
        .get("uploader")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| media.author_name.clone());
    let author_nickname = info
        .get("channel")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| media.author_nickname.clone());
    let author_id = info
        .get("uploader_id")
        .and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .or_else(|| media.author_id.clone());
    let create_time = info
        .get("timestamp")
        .and_then(Value::as_i64)
        .or(media.create_time);
    let cover_url = info
        .get("thumbnail")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            info.get("thumbnails")
                .and_then(Value::as_array)
                .and_then(|a| a.last())
                .and_then(|t| t.get("url"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .or_else(|| media.cover_url.clone());

    // Persist the cover into the app cache. Failure to fetch a cover must never
    // fail the download itself.
    let cover_path = match (&cover_url, settings.save_covers) {
        (Some(url), true) => {
            ensure_cover(http, paths, &media.platform_id, url, &media.web_url).await
        }
        _ => None,
    }
    .map(|p| p.to_string_lossy().to_string())
    .or_else(|| media.cover_path.clone());

    let captions_saved = settings.save_captions
        && (description
            .as_ref()
            .map(|d| !d.trim().is_empty())
            .unwrap_or(false)
            || has_sidecar_subtitle(&folder, &stem));

    let metadata = serde_json::json!({
        "stats": {
            "views": info.get("view_count").and_then(Value::as_i64).unwrap_or(0),
            "likes": info.get("like_count").and_then(Value::as_i64).unwrap_or(0),
            "comments": info.get("comment_count").and_then(Value::as_i64).unwrap_or(0),
            "shares": info.get("repost_count").and_then(Value::as_i64).unwrap_or(0),
            "saves": info.get("save_count").and_then(Value::as_i64).unwrap_or(0),
        },
        "formatId": info.get("format_id"),
        "formatNote": info.get("format_note"),
        "extractor": info.get("extractor"),
        "webpageUrl": info.get("webpage_url"),
    });
    let _ = trim_title(&description.clone().unwrap_or_default(), 120);

    if !settings.save_metadata_json {
        let _ = tokio::fs::remove_file(&info_path).await;
    }

    Ok(DownloadCompletion {
        file_path: media_path.to_string_lossy().to_string(),
        file_name: media_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string(),
        file_size,
        width,
        height,
        duration_ms,
        resolution,
        has_watermark,
        cover_path,
        captions_saved,
        description,
        author_id,
        author_name,
        author_nickname,
        create_time,
        metadata: Some(metadata),
    })
}

fn find_existing_media(folder: &Path, stem: &str) -> Option<PathBuf> {
    for ext in VIDEO_EXTS {
        let direct = folder.join(format!("{stem}.{ext}"));
        if direct.is_file() && store::file_size_of(&direct) > 0 {
            return Some(direct);
        }
    }
    // Photo posts may be emitted as `stem_1.jpg`, `stem_2.jpg`, ...
    let prefix = format!("{stem}_");
    let entries = std::fs::read_dir(folder).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            name.starts_with(&prefix)
                && VIDEO_EXTS.contains(&ext.as_str())
                && store::file_size_of(p) > 0
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

fn has_sidecar_subtitle(folder: &Path, stem: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.filter_map(|e| e.ok()).any(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        name.starts_with(stem)
            && (name.ends_with(".vtt") || name.ends_with(".srt") || name.ends_with(".json3"))
    })
}

fn parse_progress(rest: &str) -> Option<ProgressUpdate> {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let percent = if parts[0].ends_with('%') {
        parts[0].trim_end_matches('%').parse::<f64>().ok()?
    } else {
        parts[0]
            .parse::<f64>()
            .ok()
            .map(|p| if p <= 1.0 { p * 100.0 } else { p })?
    };
    let num = |s: &str| -> Option<i64> {
        if s == "NA" || s == "None" || s == "N/A" {
            None
        } else {
            s.parse::<f64>().ok().map(|v| v as i64)
        }
    };
    let downloaded = num(parts[1]).unwrap_or(0);
    let total = num(parts[2]).or_else(|| num(parts[3]));
    let speed = num(parts[4]).unwrap_or(0);
    Some(ProgressUpdate {
        progress: (percent / 100.0).clamp(0.0, 1.0),
        downloaded_bytes: downloaded,
        total_bytes: total,
        speed_bps: speed,
    })
}

/// Download a cover/avatar image into the app cache atomically. Returns the
/// cached path on success. Existing files >= 1 KB are reused.
pub async fn ensure_cover(
    http: &reqwest::Client,
    paths: &AppPaths,
    platform_id: &str,
    url: &str,
    referer: &str,
) -> Option<PathBuf> {
    if url.trim().is_empty() {
        return None;
    }
    let dest = paths.cover_path(platform_id);
    if dest.is_file() && store::file_size_of(&dest) > 1024 {
        return Some(dest);
    }
    let resp = http
        .get(url)
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .header(reqwest::header::REFERER, if referer.is_empty() { "https://www.tiktok.com/" } else { referer })
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() <= 1024 {
        return None;
    }
    tokio::fs::create_dir_all(&paths.covers_dir).await.ok()?;
    let temp = dest.with_extension("part");
    tokio::fs::write(&temp, &bytes).await.ok()?;
    tokio::fs::rename(&temp, &dest).await.ok()?;
    Some(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_line() {
        let p = parse_progress(" 42.5% 102400 307200 NA 51200.0").unwrap();
        assert!((p.progress - 0.425).abs() < 1e-6);
        assert_eq!(p.downloaded_bytes, 102_400);
        assert_eq!(p.total_bytes, Some(307_200));
        assert_eq!(p.speed_bps, 51_200);
    }

    #[test]
    fn parses_progress_with_estimate_and_na() {
        let p = parse_progress("NA NA NA NA NA").unwrap_or_default();
        assert_eq!(p.progress, 0.0);
        let p = parse_progress("10.0% 100 NA 1000 20").unwrap();
        assert_eq!(p.total_bytes, Some(1000));
        assert_eq!(p.speed_bps, 20);
    }
}
