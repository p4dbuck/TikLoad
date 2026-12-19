//! Watermark cleanup backed by ffmpeg's `delogo` filter.
//!
//! The filter needs concrete pixel coordinates, so video dimensions are
//! probed first. The watermark region is estimated in the bottom-right corner
//! (TikTok's standard placement) and the original file is preserved next to the
//! cleaned copy, which gets a `_nowm.mp4` suffix.

use crate::extract::clean_error;
use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub async fn remove_watermark(ffmpeg: &Path, input: &Path) -> Result<PathBuf> {
    if !input.is_file() {
        bail!("Исходный файл не найден: {}", input.display());
    }
    let (width, height) = probe_dimensions(ffmpeg, input).await?;
    let w = ((width as f64 * 0.25).round() as i64).max(40);
    let h = ((height as f64 * 0.095).round() as i64).max(24);
    let margin_x = ((width as f64 * 0.012).round() as i64).max(4);
    let margin_y = ((height as f64 * 0.025).round() as i64).max(4);
    let x = (width as i64 - w - margin_x).max(0);
    let y = (height as i64 - h - margin_y).max(0);

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let stem = stem.strip_suffix("_nowm").unwrap_or(stem);
    let output = input.with_file_name(format!("{stem}_nowm.mp4"));
    let temp = input.with_file_name(format!("{stem}_nowm.part.mp4"));

    let filter = format!("delogo=x={x}:y={y}:w={w}:h={h}:show=0");
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(input)
        .arg("-vf")
        .arg(&filter)
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("medium")
        .arg("-crf")
        .arg("18")
        .arg("-c:a")
        .arg("copy")
        .arg("-movflags")
        .arg("+faststart")
        .arg(&temp)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output_result = tokio::time::timeout(Duration::from_secs(1800), cmd.output())
        .await
        .map_err(|_| anyhow!("ffmpeg не завершился за 30 минут"))?
        .context("не удалось запустить ffmpeg")?;
    if !output_result.status.success() {
        let _ = tokio::fs::remove_file(&temp).await;
        let msg = clean_error(&String::from_utf8_lossy(&output_result.stderr));
        bail!(
            "ffmpeg: {}",
            if msg.is_empty() {
                "ошибка обработки видео".into()
            } else {
                msg
            }
        );
    }
    if tokio::fs::metadata(&temp)
        .await
        .map(|m| m.len())
        .unwrap_or(0)
        < 10_000
    {
        let _ = tokio::fs::remove_file(&temp).await;
        bail!("ffmpeg создал пустой файл");
    }
    if tokio::fs::try_exists(&output).await.unwrap_or(false) {
        tokio::fs::remove_file(&output).await.ok();
    }
    tokio::fs::rename(&temp, &output)
        .await
        .context("не удалось сохранить очищенное видео")?;
    Ok(output)
}

async fn probe_dimensions(ffmpeg: &Path, input: &Path) -> Result<(u32, u32)> {
    let output = Command::new(ffmpeg)
        .arg("-hide_banner")
        .arg("-i")
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .context("не удалось запустить ffmpeg для определения размера видео")?;
    let text = String::from_utf8_lossy(&output.stderr);
    let re = Regex::new(r"Video:.*?(\d{2,5})x(\d{2,5})[\s,\[]").context("regex")?;
    if let Some(caps) = re.captures(&text) {
        let w: u32 = caps[1].parse().unwrap_or(0);
        let h: u32 = caps[2].parse().unwrap_or(0);
        if w >= 64 && h >= 64 {
            return Ok((w, h));
        }
    }
    bail!("не удалось определить разрешение видео (возможно, файл повреждён)");
}

/// Filename helper used by tests and callers that want to avoid overwriting.
pub fn watermark_output_path(input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let stem = stem.strip_suffix("_nowm").unwrap_or(stem);
    input.with_file_name(format!("{stem}_nowm.mp4"))
}
