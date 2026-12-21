//! Native TikTok extractors implemented directly over reqwest.
//!
//! * Creator feeds use TikTok's paginated web endpoint (`/api/creator/item_list/`).
//! * Sound feeds use the mobile music feed endpoint with cursor pagination.
//! * Hashtags fall back to the public embed page (recent 10 items); the optional
//!   Chrome-backed extractor in `browser.rs` is used for deeper scans when a
//!   Chromium browser is available.

use super::trim_title;
use crate::models::*;
use anyhow::{Context, Result, anyhow, bail};
use reqwest::header::{
    ACCEPT, ACCEPT_LANGUAGE, COOKIE, HeaderMap, HeaderValue, REFERER, USER_AGENT,
};
use serde_json::Value;
use std::time::Duration;

const WEB_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const APP_UA: &str = "com.zhiliaoapp.musically/2023501030 (Linux; U; Android 13; en_US; Pixel 7; Build/TD1A.220804.031; Cronet/58.0.2991.0)";
const MAX_PAGES: usize = 600;

#[derive(Clone)]
pub struct NativeClient {
    http: reqwest::Client,
}

/// Profile information for the currently signed-in TikTok account, as returned
/// by the account info endpoint. Every field is optional because TikTok's
/// response shape can vary between regions and web builds.
#[derive(Debug, Clone, Default)]
pub struct AccountInfo {
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub sec_uid: Option<String>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
}

impl NativeClient {
    pub fn new(proxy: Option<&str>) -> Result<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(35))
            .connect_timeout(Duration::from_secs(15))
            .user_agent(WEB_UA);
        if let Some(proxy) = proxy.map(str::trim).filter(|p| !p.is_empty()) {
            builder = builder.proxy(
                reqwest::Proxy::all(proxy)
                    .with_context(|| format!("некорректный прокси {proxy}"))?,
            );
        }
        let http = builder.build().context("cannot build HTTP client")?;
        Ok(Self { http })
    }

    fn web_headers(&self, referer: &str) -> HeaderMap {
        self.web_headers_with_cookie(referer, None)
    }

    fn web_headers_with_cookie(&self, referer: &str, cookie_header: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(WEB_UA));
        h.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        h.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
        h.insert(
            REFERER,
            HeaderValue::from_str(referer)
                .unwrap_or(HeaderValue::from_static("https://www.tiktok.com/")),
        );
        h.insert("sec-fetch-dest", HeaderValue::from_static("empty"));
        h.insert("sec-fetch-mode", HeaderValue::from_static("cors"));
        h.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        let cookie_value = match cookie_header.map(str::trim).filter(|c| !c.is_empty()) {
            Some(session) => {
                if crate::account::header_cookie_value(session, "ttwid").is_some() {
                    session.to_string()
                } else {
                    format!("ttwid=1%7C{}; {session}", random_hex(16))
                }
            }
            None => format!("ttwid=1%7C{}", random_hex(16)),
        };
        if let Ok(cookie) = HeaderValue::from_str(&cookie_value) {
            h.insert(COOKIE, cookie);
        }
        h
    }

    fn app_headers(&self) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(APP_UA));
        h.insert(ACCEPT, HeaderValue::from_static("application/json"));
        let hex = random_hex(80);
        if let Ok(cookie) = HeaderValue::from_str(&format!("odin_tt={hex}")) {
            h.insert(COOKIE, cookie);
        }
        h
    }

    /// Fetch the creator feed, newest first. `limit` stops pagination early.
    pub async fn fetch_user(&self, handle: &str, limit: Option<usize>) -> Result<ExtractionResult> {
        let handle = handle.trim().trim_start_matches('@');
        let device_id: u64 = random_device_id();
        let verify_fp = format!("verify_{}", random_hex(7));
        let mut cursor: i64 = chrono::Utc::now().timestamp_millis();
        let mut items: Vec<RemoteMedia> = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut profile = RemoteProfile::default();
        let mut complete = true;
        let mut empty_pages = 0usize;

        // Fetch the public profile page first: it yields the stable secUid and
        // numeric author id that the creator feed API expects on every request
        // (including the very first one), and gives us nickname/avatar/bio even
        // for accounts with zero videos. Without secUid the API answers HTTP 400.
        let mut sec_uid: Option<String> = None;
        let mut author_id: Option<String> = None;
        if let Some((title, avatar, sec, uid, bio)) = self.fetch_user_profile_meta(handle).await {
            if let Some(err_title) = title.as_deref().filter(|t| t.starts_with("ERROR:")) {
                bail!("{}", err_title.trim_start_matches("ERROR:"));
            }
            profile.title = title;
            profile.avatar_url = avatar;
            profile.external_id = sec.clone();
            profile.nickname = profile.title.clone();
            profile.bio = bio;
            sec_uid = sec;
            author_id = uid;
        }

        for page in 0..MAX_PAGES {
            if let Some(l) = limit {
                if items.len() >= l {
                    complete = false;
                    break;
                }
            }
            let mut params: Vec<(String, String)> = vec![
                ("aid", "1988"),
                ("app_language", "en"),
                ("app_name", "tiktok_web"),
                ("browser_language", "en-US"),
                ("browser_name", "Mozilla"),
                ("browser_online", "true"),
                ("browser_platform", "Win32"),
                ("browser_version", "5.0 (Windows)"),
                ("channel", "tiktok_web"),
                ("cookie_enabled", "true"),
                ("count", "15"),
                ("cursor", &cursor.to_string()),
                ("device_id", &device_id.to_string()),
                ("device_platform", "web_pc"),
                ("focus_state", "true"),
                ("from_page", "user"),
                ("history_len", "2"),
                ("is_fullscreen", "false"),
                ("is_page_visible", "true"),
                ("language", "en"),
                ("os", "windows"),
                ("priority_region", ""),
                ("referer", ""),
                ("region", "US"),
                ("screen_height", "1080"),
                ("screen_width", "1920"),
                ("type", "1"),
                ("tz_name", "UTC"),
                ("verifyFp", &verify_fp),
                ("webcast_language", "en"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            if let Some(sec) = &sec_uid {
                params.push(("secUid".into(), sec.clone()));
            }
            if let Some(aid) = &author_id {
                params.push(("authorId".into(), aid.clone()));
            }
            let referer = format!("https://www.tiktok.com/@{handle}");
            let resp = self
                .http
                .get("https://www.tiktok.com/api/creator/item_list/")
                .query(&params)
                .headers(self.web_headers(&referer))
                .send()
                .await
                .with_context(|| "TikTok creator API request failed")?;
            let status = resp.status();
            let body = resp.bytes().await.context("cannot read TikTok response")?;
            if !status.is_success() {
                bail!("TikTok creator API returned HTTP {}", status.as_u16());
            }
            if body.is_empty() {
                if page == 0 && items.is_empty() {
                    bail!(
                        "TikTok вернул пустой ответ. Аккаунт закрыт, удалён или временно недоступен."
                    );
                }
                complete = false;
                break;
            }
            let json: Value =
                serde_json::from_slice(&body).context("TikTok creator API returned non-JSON")?;
            let list = json
                .get("itemList")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let has_more_previous = json
                .get("hasMorePrevious")
                .and_then(Value::as_bool)
                .unwrap_or(!list.is_empty());
            if list.is_empty() {
                empty_pages += 1;
                // A gap in posting dates: step back a week, like the reference extractor.
                if empty_pages >= 3 || !has_more_previous || page > 12 {
                    complete = has_more_previous == false;
                    break;
                }
                cursor -= 7 * 86_400_000;
                continue;
            }
            empty_pages = 0;
            let mut page_new = 0usize;
            let mut oldest_create: Option<i64> = None;
            for raw in &list {
                let Some(remote) = parse_web_item(raw, handle) else {
                    continue;
                };
                if oldest_create
                    .map(|c| remote.create_time.unwrap_or(c) < c)
                    .unwrap_or(true)
                {
                    if let Some(c) = remote.create_time {
                        oldest_create = Some(c);
                    }
                }
                if profile.external_id.is_none() {
                    let a = &raw["author"];
                    profile = RemoteProfile {
                        title: str_of(&a["nickname"]),
                        avatar_url: first_str(&[
                            &a["avatarLarger"],
                            &a["avatarMedium"],
                            &a["avatarThumb"],
                        ]),
                        external_id: str_of(&a["secUid"]),
                        nickname: str_of(&a["nickname"]),
                        bio: str_of(&a["signature"]),
                    };
                    sec_uid = profile.external_id.clone();
                    author_id = str_of(&a["id"]);
                }
                if seen.insert(remote.platform_id.clone()) {
                    items.push(remote);
                    page_new += 1;
                    if let Some(l) = limit {
                        if items.len() >= l {
                            break;
                        }
                    }
                }
            }
            if let Some(l) = limit {
                if items.len() >= l {
                    complete = false;
                    break;
                }
            }
            if !has_more_previous {
                complete = true;
                break;
            }
            let new_cursor = oldest_create
                .map(|c| c * 1000)
                .filter(|c| *c > 0 && *c < cursor)
                .unwrap_or(cursor - 7 * 86_400_000);
            if new_cursor < 1_472_706_000_000 {
                complete = true;
                break;
            }
            let _ = page_new;
            cursor = new_cursor;
            if page % 3 == 2 {
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        }

        if items.is_empty() {
            bail!(
                "В аккаунте @{handle} не найдено доступных видео (аккаунт пуст, закрыт или удалён)"
            );
        }
        Ok(ExtractionResult {
            profile,
            items,
            complete,
            provider: "tiktok-web".into(),
            warnings: Vec::new(),
        })
    }

    /// Resolve a public profile header: (nickname, avatar, secUid, userId, bio).
    /// Optional session cookies are attached for region/age-restricted pages.
    pub async fn resolve_profile(
        &self,
        handle: &str,
        cookie_header: Option<&str>,
    ) -> Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> {
        self.fetch_user_profile_meta_with_cookie(handle, cookie_header)
            .await
    }

    async fn fetch_user_profile_meta(
        &self,
        handle: &str,
    ) -> Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> {
        self.fetch_user_profile_meta_with_cookie(handle, None).await
    }

    async fn fetch_user_profile_meta_with_cookie(
        &self,
        handle: &str,
        cookie_header: Option<&str>,
    ) -> Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> {
        let url = format!("https://www.tiktok.com/@{handle}");
        let resp = self
            .http
            .get(&url)
            .headers(self.web_headers_with_cookie("https://www.tiktok.com/", cookie_header))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let html = resp.text().await.ok()?;
        let data = extract_universal_data(&html)?;
        let detail = data.pointer("/__DEFAULT_SCOPE__/webapp.user-detail")?;
        if let Some(code) = detail.get("statusCode").and_then(Value::as_i64) {
            if code != 0 {
                let msg = detail
                    .get("statusMsg")
                    .and_then(Value::as_str)
                    .unwrap_or("Аккаунт недоступен");
                return Some((Some(format!("ERROR:{msg}")), None, None, None, None));
            }
        }
        let user = detail.pointer("/userInfo/user")?;
        Some((
            str_of(&user["nickname"]),
            first_str(&[
                &user["avatarLarger"],
                &user["avatarMedium"],
                &user["avatarThumb"],
            ]),
            str_of(&user["secUid"]),
            str_of(&user["id"]),
            str_of(&user["signature"]),
        ))
    }

    /// Fetch videos that use a sound. Uses the mobile music feed endpoint.
    pub async fn fetch_music(
        &self,
        music_id: &str,
        limit: Option<usize>,
    ) -> Result<ExtractionResult> {
        let mut cursor: i64 = 0;
        let mut device_id: u64 = random_device_id();
        let cdid = {
            let mut b = [0u8; 16];
            for byte in &mut b {
                *byte = rand::random::<u8>();
            }
            b[6] = (b[6] & 0x0f) | 0x40;
            b[8] = (b[8] & 0x3f) | 0x80;
            let hex = b.iter().map(|x| format!("{x:02x}")).collect::<String>();
            format!(
                "{}-{}-{}-{}-{}",
                &hex[0..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..32]
            )
        };
        let mut items = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut title: Option<String> = None;
        let mut author: Option<String> = None;
        let mut complete = true;
        let mut stop = false;

        for page in 0..MAX_PAGES {
            if stop {
                break;
            }
            if let Some(l) = limit {
                if items.len() >= l {
                    complete = false;
                    break;
                }
            }
            let ts_ms = chrono::Utc::now().timestamp_millis();
            let params: Vec<(String, String)> = vec![
                ("device_platform", "android"),
                ("os", "android"),
                ("ssmix", "a"),
                ("_rticket", &ts_ms.to_string()),
                ("cdid", &cdid),
                ("channel", "googleplay"),
                ("aid", "0"),
                ("app_name", "musical_ly"),
                ("version_code", "350103"),
                ("version_name", "35.1.3"),
                ("manifest_version_code", "2023501030"),
                ("update_version_code", "2023501030"),
                ("ab_version", "35.1.3"),
                ("resolution", "1080*2400"),
                ("dpi", "420"),
                ("device_type", "Pixel 7"),
                ("browser_language", "en-US"),
                ("browser_name", "Mozilla"),
                ("browser_online", "true"),
                ("browser_platform", "Win32"),
                ("browser_version", "5.0 (Windows)"),
                ("cookie_enabled", "true"),
                ("device_id", &device_id.to_string()),
                ("language", "en"),
                ("os_api", "33"),
                ("os_version", "13"),
                ("ac", "wifi"),
                ("cpu_support64", "true"),
                ("is_charging", "1"),
                ("tz_offset", "0"),
                ("music_id", music_id),
                ("cursor", &cursor.to_string()),
                ("count", "20"),
                ("type", "5"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();

            let mut last_error: Option<anyhow::Error> = None;
            let mut body: Option<Vec<u8>> = None;
            for host in [
                "api16-normal-c-useast1a.tiktokv.com",
                "api16-normal-c-alisg.tiktokv.com",
            ] {
                let url = format!("https://{host}/aweme/v1/music/aweme/");
                match self
                    .http
                    .get(&url)
                    .query(&params)
                    .headers(self.app_headers())
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                        Ok(bytes) if !bytes.is_empty() => {
                            body = Some(bytes.to_vec());
                            break;
                        }
                        Ok(_) => {
                            last_error =
                                Some(anyhow!("TikTok music API returned an empty response"))
                        }
                        Err(e) => last_error = Some(anyhow!("cannot read music API response: {e}")),
                    },
                    Ok(resp) => {
                        last_error = Some(anyhow!(
                            "TikTok music API returned HTTP {}",
                            resp.status().as_u16()
                        ))
                    }
                    Err(e) => last_error = Some(anyhow!("TikTok music API request failed: {e}")),
                }
            }
            let Some(body) = body else {
                if page == 0 {
                    return Err(
                        last_error.unwrap_or_else(|| anyhow!("TikTok music API unavailable"))
                    );
                }
                complete = false;
                break;
            };
            let json: Value =
                serde_json::from_slice(&body).context("TikTok music API returned non-JSON")?;
            let list = json
                .get("aweme_list")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if list.is_empty() {
                // Empty first page means the API refused the request (region/format changed).
                if page == 0 {
                    bail!(
                        "TikTok не вернул видео для этого звука. Проверьте ссылку или попробуйте позже."
                    );
                }
                break;
            }
            for raw in &list {
                if let Some(remote) = parse_app_item(raw) {
                    if title.is_none() {
                        title = remote.music_title.clone();
                        author = remote.music_author.clone();
                    }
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
            let has_more = json.get("has_more").map(json_truthy).unwrap_or(false);
            let next_cursor = json.get("cursor").and_then(value_as_i64).unwrap_or(cursor);
            if !has_more || next_cursor == cursor {
                complete = true;
                stop = true;
            } else {
                cursor = next_cursor;
                if let Some(l) = limit {
                    if items.len() >= l {
                        complete = false;
                        stop = true;
                    }
                }
                // Rotate device id occasionally to avoid sticky cursor behavior.
                if page > 0 && page % 8 == 0 {
                    device_id = random_device_id();
                }
                tokio::time::sleep(Duration::from_millis(220)).await;
            }
        }

        if items.is_empty() {
            bail!("Для этого звука не найдено видео");
        }
        let title_text = match (&title, &author) {
            (Some(t), Some(a)) if !t.is_empty() => Some(format!("{t} — {a}")),
            (Some(t), _) if !t.is_empty() => Some(t.clone()),
            _ => None,
        };
        Ok(ExtractionResult {
            profile: RemoteProfile {
                title: title_text,
                avatar_url: None,
                external_id: Some(music_id.to_string()),
                nickname: author,
                bio: None,
            },
            items,
            complete,
            provider: "tiktok-music".into(),
            warnings: Vec::new(),
        })
    }

    /// Validate a TikTok web session and return the signed-in account's
    /// profile fields from `/passport/web/account/info/`. `Ok(None)` means the
    /// cookies are expired/invalid; `Err` means a network/HTTP problem.
    pub async fn fetch_account_info(&self, cookie_header: &str) -> Result<Option<AccountInfo>> {
        let url = "https://www.tiktok.com/passport/web/account/info/?aid=1988&app_language=en&app_name=tiktok_web&browser_language=en-US&browser_name=Mozilla&browser_online=true&browser_platform=Win32&browser_version=5.0%20(Windows)&channel=tiktok_web&cookie_enabled=true&device_platform=web_pc&language=en&os=windows&priority_region=US&region=US&tz_name=UTC";
        let resp = self
            .http
            .get(url)
            .headers(self.web_headers_with_cookie("https://www.tiktok.com/", Some(cookie_header)))
            .send()
            .await
            .context("TikTok account info request failed")?;
        if !resp.status().is_success() {
            bail!(
                "TikTok account info returned HTTP {}",
                resp.status().as_u16()
            );
        }
        let text = resp.text().await.context("cannot read account info")?;
        if text.trim().is_empty() {
            return Ok(None);
        }
        let json: Value =
            serde_json::from_str(&text).context("TikTok account info returned non-JSON")?;
        let data = &json["data"];
        let code = json
            .get("error_code")
            .and_then(value_as_i64)
            .or_else(|| data.get("error_code").and_then(value_as_i64))
            .or_else(|| json.get("statusCode").and_then(value_as_i64))
            .or_else(|| json.get("status_code").and_then(value_as_i64))
            .unwrap_or(0);
        if code != 0 {
            return Ok(None);
        }
        // Web builds have used several shapes: fields directly on `data`,
        // nested under `data.user`, `data.userInfo`, `data.user_info` or `data.account`.
        let nested_candidates = [
            &data["user"],
            &data["userInfo"],
            &data["user_info"],
            &data["account"],
            &data["profile"],
        ];
        let pick = |keys: &[&str]| -> Option<String> {
            for key in keys {
                if let Some(v) = data.get(*key).and_then(value_as_str) {
                    return Some(v);
                }
                for nested in nested_candidates {
                    if let Some(v) = nested.get(*key).and_then(value_as_str) {
                        return Some(v);
                    }
                }
            }
            None
        };
        let user_id = pick(&["user_id_str", "user_id", "uid", "userId"])
            .filter(|s| !s.is_empty() && s != "0");
        let username = pick(&["username", "unique_id", "uniqueId", "handle"])
            .map(|s| s.trim_start_matches('@').to_string())
            .filter(|s| !s.is_empty());
        let sec_uid = pick(&["sec_uid", "secUid", "sec_user_id"]).filter(|s| !s.is_empty());
        let nickname = pick(&["nickname", "nick_name", "display_name"]);
        let avatar_url = pick(&[
            "avatar_url",
            "avatarUrl",
            "avatar_larger",
            "avatar_medium",
            "avatar_thumb",
        ]);
        if user_id.is_none() && username.is_none() && sec_uid.is_none() {
            return Ok(None);
        }
        Ok(Some(AccountInfo {
            user_id,
            username,
            sec_uid,
            nickname,
            avatar_url,
        }))
    }

    /// Validate a TikTok web session and return the numeric user id when the
    /// session is alive. `Ok(None)` means the cookies are expired/invalid;
    /// `Err` means a network/HTTP problem.
    pub async fn fetch_account_user_id(&self, cookie_header: &str) -> Result<Option<String>> {
        Ok(self
            .fetch_account_info(cookie_header)
            .await?
            .and_then(|info| info.user_id))
    }

    /// Videos the account liked (`/api/favorite/item_list/`). Works for the
    /// logged-in account with session cookies; may also work for accounts with
    /// public likes. Newest likes come first.
    pub async fn fetch_liked(
        &self,
        username: &str,
        sec_uid: &str,
        cookie_header: &str,
        limit: Option<usize>,
    ) -> Result<ExtractionResult> {
        self.fetch_item_list_api("liked", username, sec_uid, cookie_header, limit)
            .await
    }

    /// Posts saved/bookmarked by the logged-in account
    /// (`/api/user/collect/item_list/`); owner-only, requires session cookies.
    pub async fn fetch_saved(
        &self,
        username: &str,
        sec_uid: &str,
        cookie_header: &str,
        limit: Option<usize>,
    ) -> Result<ExtractionResult> {
        self.fetch_item_list_api("saved", username, sec_uid, cookie_header, limit)
            .await
    }

    async fn fetch_item_list_api(
        &self,
        mode: &str,
        username: &str,
        sec_uid: &str,
        cookie_header: &str,
        limit: Option<usize>,
    ) -> Result<ExtractionResult> {
        let endpoint = if mode == "liked" {
            "https://www.tiktok.com/api/favorite/item_list/"
        } else {
            "https://www.tiktok.com/api/user/collect/item_list/"
        };
        let device_id = crate::account::header_cookie_value(cookie_header, "tt_device_id")
            .or_else(|| crate::account::header_cookie_value(cookie_header, "device_id"))
            .unwrap_or_else(|| random_device_id().to_string());
        let verify_fp = crate::account::header_cookie_value(cookie_header, "s_v_web_id")
            .filter(|v| v.starts_with("verify_"))
            .unwrap_or_else(|| format!("verify_{}", random_hex(7)));
        let ms_token =
            crate::account::header_cookie_value(cookie_header, "msToken").unwrap_or_default();
        let mut cursor = "0".to_string();
        let mut items: Vec<RemoteMedia> = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut complete = true;
        let referer = format!("https://www.tiktok.com/@{username}");
        let mut pages_with_items = 0usize;

        for page in 0..MAX_PAGES {
            if let Some(l) = limit {
                if items.len() >= l {
                    complete = false;
                    break;
                }
            }
            let mut params: Vec<(String, String)> = vec![
                ("aid", "1988"),
                ("app_language", "en"),
                ("app_name", "tiktok_web"),
                ("browser_language", "en-US"),
                ("browser_name", "Mozilla"),
                ("browser_online", "true"),
                ("browser_platform", "Win32"),
                ("browser_version", "5.0 (Windows)"),
                ("channel", "tiktok_web"),
                ("cookie_enabled", "true"),
                ("count", "30"),
                ("cursor", &cursor),
                ("coverFormat", "2"),
                ("device_id", &device_id),
                ("device_platform", "web_pc"),
                ("focus_state", "true"),
                ("from_page", "user"),
                ("history_len", "4"),
                ("is_fullscreen", "false"),
                ("is_page_visible", "true"),
                ("language", "en"),
                ("os", "windows"),
                ("priority_region", "US"),
                ("referer", ""),
                ("region", "US"),
                ("root_referer", "https://www.tiktok.com/"),
                ("screen_height", "1080"),
                ("screen_width", "1920"),
                ("tz_name", "UTC"),
                ("verifyFp", &verify_fp),
                ("webcast_language", "en"),
                ("secUid", sec_uid),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            if mode == "saved" {
                params.push(("needPinnedItemIds".into(), "true".into()));
                params.push(("post_item_list_request_type".into(), "0".into()));
            }
            if !ms_token.is_empty() {
                params.push(("msToken".into(), ms_token.clone()));
            }
            let resp = self
                .http
                .get(endpoint)
                .query(&params)
                .headers(self.web_headers_with_cookie(&referer, Some(cookie_header)))
                .send()
                .await
                .context("TikTok list API request failed")?;
            let status = resp.status();
            let body = resp
                .bytes()
                .await
                .context("cannot read TikTok list response")?;
            if !status.is_success() {
                bail!("TikTok list API returned HTTP {}", status.as_u16());
            }
            if body.is_empty() {
                bail!("TikTok вернул пустой ответ. Войдите в аккаунт заново или попробуйте позже.");
            }
            let json: Value =
                serde_json::from_slice(&body).context("TikTok list API returned non-JSON")?;
            let status_code = json
                .get("statusCode")
                .and_then(value_as_i64)
                .or_else(|| json.get("status_code").and_then(value_as_i64))
                .unwrap_or(0);
            if status_code != 0 {
                if status_code == 8 {
                    bail!("Сессия TikTok истекла. Войдите в аккаунт заново.");
                }
                let msg = json
                    .get("statusMsg")
                    .or_else(|| json.get("status_msg"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                bail!(
                    "TikTok отклонил запрос списка (код {status_code}{}). Войдите в аккаунт заново.",
                    if msg.is_empty() {
                        String::new()
                    } else {
                        format!(": {msg}")
                    }
                );
            }
            let Some(list) = json
                .get("itemList")
                .or_else(|| json.get("item_list"))
                .and_then(Value::as_array)
            else {
                if page == 0 {
                    if mode == "liked" {
                        bail!("Список понравившихся пуст или скрыт настройками приватности.");
                    }
                    bail!("TikTok не вернул сохранённые видео. Войдите в аккаунт заново.");
                }
                break;
            };
            if list.is_empty() {
                break;
            }
            pages_with_items += 1;
            for raw in list {
                if let Some(remote) = parse_web_item(raw, username) {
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
            if let Some(l) = limit {
                if items.len() >= l {
                    complete = false;
                    break;
                }
            }
            let has_more = json
                .get("hasMore")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let next_cursor = json
                .get("cursor")
                .map(|c| value_as_str(c).unwrap_or_default())
                .unwrap_or_default();
            if !has_more || next_cursor.is_empty() || next_cursor == cursor {
                complete = true;
                break;
            }
            cursor = next_cursor;
            if page % 4 == 3 {
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        }

        if items.is_empty() {
            if mode == "liked" {
                bail!("В понравившихся нет видео или список скрыт настройками приватности.");
            }
            bail!("Сохранённых видео нет или TikTok не отдал список.");
        }
        let _ = pages_with_items;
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
                "tiktok-liked".into()
            } else {
                "tiktok-saved".into()
            },
            warnings: Vec::new(),
        })
    }

    /// Public embed page fallback for hashtags. Returns at most 807 recent items
    /// (TikTok hardcodes 10 per embed page, no pagination).
    pub async fn fetch_hashtag_embed(&self, tag: &str) -> Result<ExtractionResult> {
        let tag = tag.trim().trim_start_matches('#');
        let url = format!(
            "https://www.tiktok.com/embed/tag/{}",
            urlencoding_encode(tag)
        );
        let resp = self
            .http
            .get(&url)
            .headers(self.web_headers("https://www.tiktok.com/"))
            .send()
            .await
            .context("TikTok embed request failed")?;
        if !resp.status().is_success() {
            bail!("TikTok embed page returned HTTP {}", resp.status().as_u16());
        }
        let html = resp.text().await.context("cannot read embed page")?;
        let Some(state) = extract_frontity_state(&html) else {
            bail!("TikTok embed page has no state");
        };
        let data = state
            .pointer("/source/data")
            .and_then(Value::as_object)
            .and_then(|m| m.values().next())
            .cloned()
            .unwrap_or(Value::Null);
        let info = data.get("embedInfo").cloned().unwrap_or(Value::Null);
        let list = data
            .get("videoList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut items = Vec::new();
        for raw in &list {
            let Some(id) = str_of(&raw["id"]) else {
                continue;
            };
            let author = str_of(&raw["authorUniqueId"]);
            let desc = raw["desc"].as_str().unwrap_or("").to_string();
            let width = value_as_i64(&raw["width"]);
            let height = value_as_i64(&raw["height"]);
            let cover = first_str(&[&raw["originCoverUrl"], &raw["coverUrl"]]);
            let web_url = match &author {
                Some(a) => format!("https://www.tiktok.com/@{a}/video/{id}"),
                None => format!("https://www.tiktok.com/@_/video/{id}"),
            };
            let views = value_as_i64(&raw["playCount"]).unwrap_or(0);
            items.push(RemoteMedia {
                platform_id: id,
                kind: "video".into(),
                web_url,
                title: trim_title(&desc, 120),
                description: desc,
                author_name: author,
                width,
                height,
                cover_url: cover,
                stats: MediaStats {
                    views,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        if items.is_empty() {
            bail!("Хэштег #{tag} не найден или не содержит видео");
        }
        let count = items.len();
        Ok(ExtractionResult {
            profile: RemoteProfile {
                title: Some(format!("#{tag}")),
                avatar_url: info
                    .get("coverUrl")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                external_id: info.get("id").and_then(value_as_str),
                nickname: None,
                bio: info
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            },
            items,
            complete: false,
            provider: "tiktok-embed".into(),
            warnings: vec![format!(
                "Встроенная страница TikTok отдала только {count} последних видео. Для полной ленты хэштега нужен Chromium/Chrome (TikLoad использует его автоматически)."
            )],
        })
    }
}

pub(crate) fn random_device_id() -> u64 {
    rand::random::<u64>() % 70_000_000_000_000_000 + 7_250_000_000_000_000_000
}

pub(crate) fn random_hex(bytes: usize) -> String {
    (0..bytes)
        .map(|_| format!("{:02x}", rand::random::<u8>()))
        .collect()
}

// ---------------------------------------------------------------------------
// JSON mapping helpers
// ---------------------------------------------------------------------------

pub fn extract_universal_data(html: &str) -> Option<Value> {
    let marker = "id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\"";
    let start = html.find(marker)?;
    let rest = &html[start..];
    let open_end = rest.find('>')? + 1;
    let rest = &rest[open_end..];
    let close = rest.find("</script>")?;
    serde_json::from_str(rest[..close].trim()).ok()
}

pub fn extract_frontity_state(html: &str) -> Option<Value> {
    let marker = "id=\"__FRONTITY_CONNECT_STATE__\"";
    let start = html.find(marker)?;
    let rest = &html[start..];
    let open_end = rest.find('>')? + 1;
    let rest = &rest[open_end..];
    let close = rest.find("</script>")?;
    serde_json::from_str(rest[..close].trim()).ok()
}

/// Parse one web `itemList` entry (creator API).
pub fn parse_web_item(raw: &Value, fallback_handle: &str) -> Option<RemoteMedia> {
    let id = value_as_str(&raw["id"])?;
    if raw
        .get("privateItem")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || raw
            .get("isProhibited")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return None;
    }
    let author = &raw["author"];
    let author_name = str_of(&author["uniqueId"]).or_else(|| Some(fallback_handle.to_string()));
    let desc = raw["desc"].as_str().unwrap_or("").to_string();
    let video = &raw["video"];
    let width = value_as_i64(&video["width"]);
    let height = value_as_i64(&video["height"]);
    let cover = first_str(&[
        &video["originCover"],
        &video["cover"],
        &video["dynamicCover"],
    ]);
    let duration_secs = value_as_i64(&video["duration"]);
    let music = &raw["music"];
    let stats = &raw["stats"];
    let web_url = format!(
        "https://www.tiktok.com/@{}/video/{}",
        author_name.as_deref().unwrap_or("_"),
        id
    );
    Some(RemoteMedia {
        platform_id: id,
        kind: "video".into(),
        web_url,
        title: trim_title(&desc, 120),
        description: desc,
        create_time: value_as_i64(&raw["createTime"]),
        author_id: value_as_str(&author["id"]),
        author_name,
        author_nickname: str_of(&author["nickname"]),
        author_avatar: first_str(&[
            &author["avatarLarger"],
            &author["avatarMedium"],
            &author["avatarThumb"],
        ]),
        music_id: value_as_str(&music["id"]),
        music_title: str_of(&music["title"]),
        music_author: str_of(&music["authorName"]),
        duration_ms: duration_secs.map(|s| s * 1000),
        width,
        height,
        cover_url: cover,
        stats: MediaStats {
            views: value_as_i64(&stats["playCount"]).unwrap_or(0),
            likes: value_as_i64(&stats["diggCount"]).unwrap_or(0),
            comments: value_as_i64(&stats["commentCount"]).unwrap_or(0),
            shares: value_as_i64(&stats["shareCount"]).unwrap_or(0),
            saves: value_as_i64(&stats["collectCount"]).unwrap_or(0),
        },
        raw: Value::Null,
    })
}

/// Parse one mobile `aweme_list` entry (music feed).
pub fn parse_app_item(raw: &Value) -> Option<RemoteMedia> {
    let id = value_as_str(&raw["aweme_id"])?;
    let author = &raw["author"];
    let author_name = str_of(&author["unique_id"]);
    let desc = raw["desc"].as_str().unwrap_or("").to_string();
    let video = &raw["video"];
    let cover = video
        .get("origin_cover")
        .or_else(|| video.get("cover"))
        .and_then(|c| c.get("url_list"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .map(str::to_string);
    let duration_ms = value_as_i64(&video["duration"]).map(|d| if d < 1000 { d * 1000 } else { d });
    let music = &raw["music"];
    let stats = &raw["statistics"];
    let is_photo = raw
        .get("image_infos")
        .and_then(Value::as_array)
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    let web_url = format!(
        "https://www.tiktok.com/@{}/video/{}",
        author_name.as_deref().unwrap_or("_"),
        id
    );
    Some(RemoteMedia {
        platform_id: id,
        kind: if is_photo {
            "photo".into()
        } else {
            "video".into()
        },
        web_url,
        title: trim_title(&desc, 120),
        description: desc,
        create_time: value_as_i64(&raw["create_time"]),
        author_id: value_as_str(&author["uid"]),
        author_name,
        author_nickname: str_of(&author["nickname"]),
        author_avatar: author
            .get("avatar_medium")
            .or_else(|| author.get("avatar_thumb"))
            .and_then(|a| a.get("url_list"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(str::to_string),
        music_id: value_as_str(&music["id_str"]).or_else(|| value_as_str(&music["id"])),
        music_title: str_of(&music["title"]),
        music_author: str_of(&music["author"]),
        duration_ms,
        width: value_as_i64(&video["width"]),
        height: value_as_i64(&video["height"]),
        cover_url: cover,
        stats: MediaStats {
            views: value_as_i64(&stats["play_count"]).unwrap_or(0),
            likes: value_as_i64(&stats["digg_count"]).unwrap_or(0),
            comments: value_as_i64(&stats["comment_count"]).unwrap_or(0),
            shares: value_as_i64(&stats["share_count"]).unwrap_or(0),
            saves: value_as_i64(&stats["collect_count"]).unwrap_or(0),
        },
        raw: Value::Null,
    })
}

pub fn value_as_str(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn value_as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn str_of(value: &Value) -> Option<String> {
    value_as_str(value)
}

fn first_str(values: &[&Value]) -> Option<String> {
    values.iter().find_map(|v| value_as_str(v))
}

fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        Value::String(s) => s == "1" || s == "true",
        _ => false,
    }
}

pub fn urlencoding_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_web_item() {
        let raw = serde_json::json!({
            "id": "123",
            "desc": "hello",
            "createTime": 1700000000,
            "author": {"id": "42", "uniqueId": "bob", "nickname": "Bob", "secUid": "MS4w", "avatarLarger": "https://a"},
            "stats": {"playCount": 10, "diggCount": 2, "commentCount": 1, "shareCount": 0, "collectCount": 3},
            "video": {"width": 720, "height": 1280, "duration": 12, "originCover": "https://c"},
            "music": {"id": "99", "title": "song", "authorName": "artist"}
        });
        let item = parse_web_item(&raw, "bob").unwrap();
        assert_eq!(item.platform_id, "123");
        assert_eq!(item.duration_ms, Some(12_000));
        assert_eq!(item.stats.likes, 2);
        assert_eq!(item.web_url, "https://www.tiktok.com/@bob/video/123");
        assert_eq!(item.music_title.as_deref(), Some("song"));
    }

    #[test]
    fn parses_app_item() {
        let raw = serde_json::json!({
            "aweme_id": "777",
            "desc": "app",
            "author": {"uid": "1", "unique_id": "alice", "nickname": "Alice", "avatar_medium": {"url_list": ["https://av"]}},
            "statistics": {"play_count": 5, "digg_count": 6, "comment_count": 7, "share_count": 8, "collect_count": 9},
            "video": {"width": 540, "height": 960, "duration": 15000, "origin_cover": {"url_list": ["https://c"]}},
            "music": {"id_str": "9", "title": "track", "author": "someone"}
        });
        let item = parse_app_item(&raw).unwrap();
        assert_eq!(item.platform_id, "777");
        assert_eq!(item.duration_ms, Some(15_000));
        assert_eq!(item.music_id.as_deref(), Some("9"));
        assert_eq!(item.author_name.as_deref(), Some("alice"));
    }

    #[test]
    fn url_encoding_works() {
        assert_eq!(urlencoding_encode("hello world"), "hello%20world");
        assert_eq!(urlencoding_encode("тест"), "%D1%82%D0%B5%D1%81%D1%82");
    }
}
