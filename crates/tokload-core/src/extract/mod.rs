//! Remote content extraction providers.

pub mod native;
pub mod ytdlp;

use crate::account::AccountSession;
use crate::models::*;
use crate::paths::AppPaths;
use anyhow::{Result, anyhow, bail};

pub fn clean_error(input: &str) -> String {
    // Drop ANSI escapes, progress noise and blank lines; keep the last few
    // meaningful lines (yt-dlp puts the actual error at the end).
    let stripped = strip_ansi(input);
    let mut lines: Vec<String> = stripped
        .lines()
        .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
        .filter(|l| !l.is_empty())
        .filter(|l| !l.starts_with("[download]") && !l.starts_with("WARNING:"))
        .collect();
    if lines.len() > 4 {
        lines = lines.split_off(lines.len() - 4);
    }
    let joined = lines.join(" · ");
    if joined.chars().count() > 420 {
        joined.chars().take(417).collect::<String>() + "..."
    } else {
        joined
    }
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

pub fn trim_title(input: &str, max_chars: usize) -> String {
    let single_line = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() <= max_chars {
        single_line
    } else {
        let mut s: String = single_line
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        s.push('…');
        s
    }
}

/// Provider facade used by the sync worker. It picks the best extractor for a
/// subscription kind and implements graceful fallbacks.
pub struct Extractor {
    pub native: native::NativeClient,
    pub paths: AppPaths,
    pub settings: Settings,
    pub session: Option<AccountSession>,
}

impl Extractor {
    pub fn new(
        paths: AppPaths,
        settings: Settings,
        session: Option<AccountSession>,
    ) -> Result<Self> {
        let native = native::NativeClient::new(settings.proxy.as_deref())?;
        Ok(Self {
            native,
            paths,
            settings,
            session,
        })
    }

    fn network(&self) -> Result<ytdlp::YtDlpNetwork> {
        let binary = ytdlp::locate_ytdlp(&self.paths, &self.settings).ok_or_else(|| {
            anyhow::anyhow!(
                "yt-dlp не установлен. Откройте «Настройки» → «Инструменты» и установите его."
            )
        })?;
        let mut net = ytdlp::YtDlpNetwork::from_settings(binary, &self.settings);
        ytdlp::apply_account_cookies(&mut net, &self.paths);
        Ok(net)
    }

    pub async fn extract(&self, sub: &Subscription, incremental: bool) -> Result<ExtractionResult> {
        match sub.kind {
            SubscriptionKind::User => {
                let limit = if incremental { Some(60) } else { None };
                match self.native.fetch_user(&sub.name, limit).await {
                    Ok(result) => Ok(result),
                    Err(native_err) => {
                        tracing::warn!(
                            "native creator API failed for @{}: {native_err:#}; falling back to yt-dlp",
                            sub.name
                        );
                        let net = self.network()?;
                        let limit = if incremental { Some(60) } else { None };
                        let mut result = ytdlp::list_flat(&net, &sub.url, limit).await?;
                        result.warnings.push(format!(
                            "Резервный источник yt-dlp (нативный API: {native_err})"
                        ));
                        Ok(result)
                    }
                }
            }
            SubscriptionKind::Sound => {
                let limit = if incremental { Some(60) } else { None };
                match self.native.fetch_music(&sub.name, limit).await {
                    Ok(result) => Ok(result),
                    Err(native_err) => {
                        tracing::warn!(
                            "native music API failed for {}: {native_err:#}; falling back to yt-dlp",
                            sub.name
                        );
                        let net = self.network()?;
                        let url = if sub.url.contains("/music/") && !sub.url.ends_with("/-") {
                            sub.url.clone()
                        } else {
                            format!("https://www.tiktok.com/music/-{}", sub.name)
                        };
                        let limit = if incremental { Some(60) } else { None };
                        let mut result = ytdlp::list_flat(&net, &url, limit).await?;
                        result.warnings.push(format!(
                            "Резервный источник yt-dlp (нативный API: {native_err})"
                        ));
                        Ok(result)
                    }
                }
            }
            SubscriptionKind::Hashtag => {
                let limit = if incremental {
                    Some(40)
                } else {
                    Some(self.settings.hashtag_scan_limit.max(20))
                };
                match crate::browser::extract_hashtag(&self.paths, &self.settings, &sub.name, limit)
                    .await
                {
                    Ok(result) => Ok(result),
                    Err(browser_err) => {
                        tracing::warn!(
                            "browser hashtag extractor unavailable for #{}: {browser_err:#}; using embed fallback",
                            sub.name
                        );
                        let mut result = self.native.fetch_hashtag_embed(&sub.name).await?;
                        result.warnings.push(format!(
                            "Глубокий сбор ленты хэштега недоступен ({browser_err}). Загружены только последние видео со встроенной страницы TikTok."
                        ));
                        Ok(result)
                    }
                }
            }
            SubscriptionKind::Video | SubscriptionKind::Collection => {
                let net = self.network()?;
                ytdlp::list_flat(&net, &sub.url, None).await
            }
            SubscriptionKind::Liked => {
                let session = self.session.as_ref().ok_or_else(|| {
                    anyhow!("Войдите в аккаунт TikTok на странице «Аккаунт», чтобы скачивать понравившиеся видео.")
                })?;
                let username = clean_handle(&sub.name).unwrap_or_else(|| session.username.clone());
                let sec_uid = self.sec_uid_for(&username, session).await.ok_or_else(|| {
                    anyhow!("Не удалось определить профиль @{username} для списка понравившихся.")
                })?;
                let limit = if incremental { Some(60) } else { None };
                self.fetch_account_collection("liked", &username, &sec_uid, session, limit)
                    .await
            }
            SubscriptionKind::Favorites => {
                let session = self.session.as_ref().ok_or_else(|| {
                    anyhow!("Войдите в аккаунт TikTok на странице «Аккаунт», чтобы скачивать сохранённые видео.")
                })?;
                let username = match clean_handle(&sub.name) {
                    Some(name) if !name.eq_ignore_ascii_case("favorites") && name != "saved" => {
                        name
                    }
                    _ => session.username.clone(),
                };
                let sec_uid = self.sec_uid_for(&username, session).await.ok_or_else(|| {
                    anyhow!("Не удалось определить профиль @{username} для сохранённых видео.")
                })?;
                let limit = if incremental { Some(60) } else { None };
                self.fetch_account_collection("saved", &username, &sec_uid, session, limit)
                    .await
            }
            SubscriptionKind::Trending => {
                bail!(
                    "Лента трендов TikTok не имеет стабильного публичного API. Используйте подписки на аккаунты, хэштеги и звуки."
                )
            }
        }
    }
}

fn clean_handle(raw: &str) -> Option<String> {
    let name = raw.trim().trim_start_matches('@').trim();
    if name.is_empty() || matches!(name, "favorites" | "saved" | "liked") {
        None
    } else {
        Some(name.to_string())
    }
}

impl Extractor {
    /// Fetch liked/saved videos. The direct HTTP endpoint is tried first; if
    /// TikTok rejects it (missing signed anti-bot parameters, expired transfer
    /// token, etc.) retry inside a real Chromium page using the stored session
    /// cookies, where TikTok's own scripts add the required signatures.
    async fn fetch_account_collection(
        &self,
        mode: &str,
        username: &str,
        sec_uid: &str,
        session: &AccountSession,
        limit: Option<usize>,
    ) -> Result<ExtractionResult> {
        let native_result = if mode == "liked" {
            self.native
                .fetch_liked(username, sec_uid, &session.cookie_header, limit)
                .await
        } else {
            self.native
                .fetch_saved(username, sec_uid, &session.cookie_header, limit)
                .await
        };
        let native_err = match native_result {
            Ok(result) if !result.items.is_empty() => return Ok(result),
            Ok(_) => None,
            Err(err) => Some(err),
        };
        if let Some(err) = &native_err {
            tracing::warn!(
                "native TikTok {} collection failed for @{username}: {err:#}; retrying in Chromium",
                if mode == "liked" { "liked" } else { "saved" }
            );
        }
        let (raw_items, complete) = crate::account::browser_collection_items(
            &self.paths,
            &session.cookies,
            username,
            sec_uid,
            mode,
            limit,
        )
        .await
        .map_err(|browser_err| {
            if let Some(native) = native_err {
                anyhow!("{browser_err:#} (нативный запрос: {native:#})")
            } else {
                browser_err
            }
        })?;
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        for raw in &raw_items {
            if let Some(remote) = crate::extract::native::parse_web_item(raw, username) {
                if seen.insert(remote.platform_id.clone()) {
                    items.push(remote);
                    if let Some(l) = limit {
                        if items.len() >= l {
                            break;
                        }
                    }
                }
            }
        }
        if items.is_empty() {
            if mode == "liked" {
                bail!("В понравившихся нет видео или список скрыт настройками приватности.");
            }
            bail!("Сохранённых видео нет или TikTok не отдал список.");
        }
        let first = &items[0];
        Ok(ExtractionResult {
            profile: RemoteProfile {
                title: first
                    .author_nickname
                    .clone()
                    .or_else(|| Some(username.to_string())),
                avatar_url: first.author_avatar.clone(),
                external_id: Some(sec_uid.to_string()),
                nickname: first.author_nickname.clone(),
                bio: None,
            },
            items,
            complete,
            provider: if mode == "liked" {
                "tiktok-liked-browser".into()
            } else {
                "tiktok-saved-browser".into()
            },
            warnings: Vec::new(),
        })
    }

    /// secUid for `username`: the logged-in account's cached value when it
    /// matches, otherwise resolved from the public profile page.
    async fn sec_uid_for(&self, username: &str, session: &AccountSession) -> Option<String> {
        if username.eq_ignore_ascii_case(&session.username) {
            if let Some(sec) = &session.sec_uid {
                return Some(sec.clone());
            }
        }
        let (title, _, sec, _, _) = self
            .native
            .resolve_profile(username, Some(&session.cookie_header))
            .await?;
        if title
            .as_deref()
            .map(|t| t.starts_with("ERROR:"))
            .unwrap_or(false)
        {
            return None;
        }
        sec
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_error_strips_noise_and_ansi() {
        let raw = "\u{1b}[0;31mERROR:\u{1b}[0m [TikTok] something failed\n[download]  10%\nWARNING: blah\nsecond line\n";
        let cleaned = clean_error(raw);
        assert_eq!(cleaned, "[TikTok] something failed · second line");
    }

    #[test]
    fn trim_title_collapses_whitespace() {
        assert_eq!(trim_title("hello\n  world", 20), "hello world");
        assert_eq!(trim_title("abcdefghij", 5), "abcd…");
    }
}
