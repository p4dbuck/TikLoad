//! Hashtag extraction beyond TikTok's public embed page.
//!
//! TikTok signs hashtag feed requests (`/api/challenge/item_list/`) with
//! rotating anti-bot tokens (`X-Gnarly`, `X-Dynosaur`, signed `msToken`) and
//! serves a slider CAPTCHA to automated Chromium sessions. Rather than ship a
//! brittle signature implementation or a captcha solver, TikLoad uses the
//! official public embed page (recent items, no auth) as a safe fallback.
//!
//! This module is the extension point for a future signed/browser provider:
//! when it returns `Ok`, `Extractor` automatically prefers it over the embed
//! fallback, and the rest of the pipeline (pagination limits, batching, UI)
//! already supports longer hashtag feeds.

use crate::models::*;
use crate::paths::AppPaths;
use anyhow::{Result, bail};

pub async fn extract_hashtag(
    _paths: &AppPaths,
    _settings: &Settings,
    _tag: &str,
    _limit: Option<usize>,
) -> Result<ExtractionResult> {
    bail!("глубокий провайдер ленты хэштега не подключён")
}
