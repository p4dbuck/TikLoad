//! Turns user input (a URL, `@handle`, `#hashtag` or plain handle) into a
//! canonical subscription target.

use crate::models::SubscriptionKind;
use anyhow::{Result, bail};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTarget {
    pub kind: SubscriptionKind,
    /// Canonical handle, hashtag name (without `#`), numeric sound id, or video/short code.
    pub name: String,
    pub title: Option<String>,
    /// Canonical TikTok URL used by extractors.
    pub url: String,
}

impl ParsedTarget {
    pub fn display_name(&self) -> String {
        match self.kind {
            SubscriptionKind::User => format!("@{}", self.name),
            SubscriptionKind::Hashtag => format!("#{}", self.name),
            SubscriptionKind::Sound => format!("#sound {}", self.name),
            _ => self.name.clone(),
        }
    }
}

pub fn parse_target(input: &str) -> Result<ParsedTarget> {
    let raw = input.trim();
    if raw.is_empty() {
        bail!("Вставьте ссылку TikTok, имя аккаунта или хэштег");
    }

    if let Some(tag) = raw.strip_prefix('#') {
        return hashtag_target(tag);
    }
    if let Some(user) = raw.strip_prefix('@') {
        return user_target(user);
    }

    let looks_like_url = raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.contains("tiktok.com/")
        || raw.contains("tiktokv.com/");
    if looks_like_url {
        let with_scheme = if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_string()
        } else {
            format!("https://{raw}")
        };
        let url = Url::parse(&with_scheme).map_err(|_| anyhow::anyhow!("Некорректная ссылка"))?;
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        if !(host == "tiktok.com"
            || host.ends_with(".tiktok.com")
            || host == "tiktokv.com"
            || host.ends_with(".tiktokv.com"))
        {
            bail!("Поддерживаются только ссылки tiktok.com");
        }
        return parse_tiktok_url(&url);
    }

    // A bare token without spaces is treated as a creator handle.
    if !raw.is_empty()
        && raw.chars().count() <= 64
        && raw
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        return user_target(raw);
    }
    bail!("Не удалось распознать «{raw}». Вставьте ссылку TikTok, @имя или #хэштег")
}

fn user_target(raw: &str) -> Result<ParsedTarget> {
    let handle = raw.trim().trim_start_matches('@').trim_end_matches('/');
    if handle.is_empty()
        || handle.len() > 64
        || !handle
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        bail!("Некорректное имя аккаунта: «{raw}»");
    }
    Ok(ParsedTarget {
        kind: SubscriptionKind::User,
        name: handle.to_string(),
        title: None,
        url: format!("https://www.tiktok.com/@{handle}"),
    })
}

fn hashtag_target(raw: &str) -> Result<ParsedTarget> {
    let tag = raw.trim().trim_start_matches('#').trim();
    if tag.is_empty()
        || tag.chars().count() > 100
        || tag
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '&' | '#'))
    {
        bail!("Некорректный хэштег: «{raw}»");
    }
    Ok(ParsedTarget {
        kind: SubscriptionKind::Hashtag,
        name: tag.to_string(),
        title: None,
        url: format!("https://www.tiktok.com/tag/{tag}"),
    })
}

fn parse_tiktok_url(url: &Url) -> Result<ParsedTarget> {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let segments: Vec<String> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).map(|p| p.to_string()).collect())
        .unwrap_or_default();

    // Short share links: vm.tiktok.com/XXXX, vt.tiktok.com/XXXX, tiktok.com/t/XXXX
    if host.starts_with("vm.") || host.starts_with("vt.") || host.starts_with("m.") {
        let code = segments.first().cloned().unwrap_or_default();
        if code.is_empty() {
            bail!("Пустая короткая ссылка TikTok");
        }
        return Ok(ParsedTarget {
            kind: SubscriptionKind::Video,
            name: code.clone(),
            title: None,
            url: url.to_string(),
        });
    }

    if segments.first().map(|s| s.as_str()) == Some("t") && segments.len() >= 2 {
        let code = segments[1].clone();
        return Ok(ParsedTarget {
            kind: SubscriptionKind::Video,
            name: code,
            title: None,
            url: url.to_string(),
        });
    }

    // /tag/name, /hashtag/name, /challenge/name
    if let Some(first) = segments.first() {
        let lower = first.to_ascii_lowercase();
        if matches!(lower.as_str(), "tag" | "hashtag" | "challenge") {
            if let Some(name) = segments.get(1) {
                return hashtag_target(name);
            }
            bail!("В ссылке на хэштег не указано его название");
        }
        if lower == "music" || lower == "sound" {
            if let Some(slug) = segments.get(1) {
                let id = slug
                    .rsplit('-')
                    .next()
                    .filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty())
                    .unwrap_or(slug.as_str());
                let title = slug
                    .strip_suffix(id)
                    .map(|s| s.trim_end_matches('-').replace('-', " "))
                    .filter(|s| !s.is_empty());
                if id.chars().all(|c| c.is_ascii_digit()) {
                    return Ok(ParsedTarget {
                        kind: SubscriptionKind::Sound,
                        name: id.to_string(),
                        title,
                        url: format!("https://www.tiktok.com/music/-{id}"),
                    });
                }
                return Ok(ParsedTarget {
                    kind: SubscriptionKind::Sound,
                    name: slug.clone(),
                    title,
                    url: format!("https://www.tiktok.com/music/{slug}"),
                });
            }
        }
    }

    // /@handle, /@handle/video/123, /@handle/collection/...-123
    if let Some(handle_part) = segments.first() {
        if let Some(handle) = handle_part.strip_prefix('@') {
            if segments.len() == 1 {
                return user_target(handle);
            }
            let second = segments[1].to_ascii_lowercase();
            match second.as_str() {
                "video" | "photo" => {
                    let id = segments
                        .get(2)
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("В ссылке на видео нет идентификатора"))?;
                    return Ok(ParsedTarget {
                        kind: SubscriptionKind::Video,
                        name: id.clone(),
                        title: None,
                        url: format!("https://www.tiktok.com/@{handle}/video/{id}"),
                    });
                }
                "collection" | "playlist" => {
                    let slug = segments
                        .get(2)
                        .cloned()
                        .unwrap_or_else(|| "collection".into());
                    let id = slug
                        .rsplit('-')
                        .next()
                        .filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty())
                        .unwrap_or("collection")
                        .to_string();
                    let title = slug
                        .strip_suffix(&id)
                        .map(|s| s.trim_end_matches('-').replace('-', " "))
                        .filter(|s| !s.is_empty());
                    return Ok(ParsedTarget {
                        kind: SubscriptionKind::Collection,
                        name: id,
                        title,
                        url: format!("https://www.tiktok.com/@{handle}/collection/{slug}"),
                    });
                }
                "liked" | "likes" => {
                    return Ok(ParsedTarget {
                        kind: SubscriptionKind::Liked,
                        name: handle.to_string(),
                        title: Some(format!("Понравившиеся @{handle}")),
                        url: format!("https://www.tiktok.com/@{handle}/liked"),
                    });
                }
                _ => {
                    // Unknown sub-page of a profile: keep the profile itself.
                    return user_target(handle);
                }
            }
        }
    }

    if segments.first().map(|s| s.to_ascii_lowercase()).as_deref() == Some("favorites") {
        return Ok(ParsedTarget {
            kind: SubscriptionKind::Favorites,
            name: "favorites".into(),
            title: Some("Избранное".into()),
            url: "https://www.tiktok.com/favorites".into(),
        });
    }
    if segments.first().map(|s| s.to_ascii_lowercase()).as_deref() == Some("foryou") {
        return Ok(ParsedTarget {
            kind: SubscriptionKind::Trending,
            name: "foryou".into(),
            title: Some("Тренды TikTok".into()),
            url: "https://www.tiktok.com/foryou".into(),
        });
    }

    // Generic video URL such as /v/123.html or /embed/v2/123
    if let Some(last) = segments.last() {
        let digits: String = last.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 15 {
            return Ok(ParsedTarget {
                kind: SubscriptionKind::Video,
                name: digits.clone(),
                title: None,
                url: format!("https://www.tiktok.com/@_/video/{digits}"),
            });
        }
    }

    bail!("Этот тип ссылки TikTok пока не поддерживается")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_handles_and_tags() {
        let t = parse_target("@tiktok").unwrap();
        assert_eq!(t.kind, SubscriptionKind::User);
        assert_eq!(t.name, "tiktok");
        assert_eq!(t.url, "https://www.tiktok.com/@tiktok");

        let t = parse_target("#funny").unwrap();
        assert_eq!(t.kind, SubscriptionKind::Hashtag);
        assert_eq!(t.name, "funny");
        assert_eq!(t.url, "https://www.tiktok.com/tag/funny");

        let t = parse_target("charlie.damelio").unwrap();
        assert_eq!(t.kind, SubscriptionKind::User);
        assert_eq!(t.name, "charlie.damelio");
    }

    #[test]
    fn parses_video_url() {
        let t = parse_target(
            "https://www.tiktok.com/@tiktok/video/7717801318034787615?is_from_webapp=1",
        )
        .unwrap();
        assert_eq!(t.kind, SubscriptionKind::Video);
        assert_eq!(t.name, "7717801318034787615");
        assert_eq!(
            t.url,
            "https://www.tiktok.com/@tiktok/video/7717801318034787615"
        );
    }

    #[test]
    fn parses_sound_url() {
        let t =
            parse_target("https://www.tiktok.com/music/Build-a-Btch-6956990112127585029").unwrap();
        assert_eq!(t.kind, SubscriptionKind::Sound);
        assert_eq!(t.name, "6956990112127585029");
        assert_eq!(t.title.as_deref(), Some("Build a Btch"));
    }

    #[test]
    fn rejects_other_sites_and_garbage() {
        assert!(parse_target("https://example.com/@foo").is_err());
        assert!(parse_target("two words").is_err());
    }
}
