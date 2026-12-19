//! Domain models shared by the engine, the importer and the native desktop UI.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Subscriptions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionKind {
    User,
    Hashtag,
    Sound,
    Video,
    Collection,
    Liked,
    Favorites,
    Trending,
}

impl SubscriptionKind {
    pub const ALL: [SubscriptionKind; 8] = [
        SubscriptionKind::User,
        SubscriptionKind::Hashtag,
        SubscriptionKind::Sound,
        SubscriptionKind::Video,
        SubscriptionKind::Collection,
        SubscriptionKind::Liked,
        SubscriptionKind::Favorites,
        SubscriptionKind::Trending,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Hashtag => "hashtag",
            Self::Sound => "sound",
            Self::Video => "video",
            Self::Collection => "collection",
            Self::Liked => "liked",
            Self::Favorites => "favorites",
            Self::Trending => "trending",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let s = value.trim().to_ascii_lowercase();
        match s.as_str() {
            "user" | "account" | "profile" | "creator" | "author" | "username" | "0" => {
                Some(Self::User)
            }
            "hashtag" | "tag" | "challenge" | "hash" => Some(Self::Hashtag),
            "sound" | "music" | "audio" | "track" => Some(Self::Sound),
            "video" | "single" | "clip" | "post" | "url" | "link" => Some(Self::Video),
            "collection" | "playlist" => Some(Self::Collection),
            "liked" | "likes" | "liked_videos" | "likedvideos" => Some(Self::Liked),
            "favorites" | "favourites" | "bookmarks" | "favorite" | "favourite" => {
                Some(Self::Favorites)
            }
            "trending" | "foryou" | "discover" | "popular" => Some(Self::Trending),
            _ => None,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::User => "Аккаунт",
            Self::Hashtag => "Хэштег",
            Self::Sound => "Звук",
            Self::Video => "Видео",
            Self::Collection => "Подборка",
            Self::Liked => "Понравившиеся",
            Self::Favorites => "Избранное",
            Self::Trending => "Тренды",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    pub kind: SubscriptionKind,
    pub name: String,
    pub title: String,
    pub url: String,
    pub folder_name: String,
    pub avatar_url: Option<String>,
    pub external_id: Option<String>,
    pub pinned: bool,
    pub auto_update: Option<bool>,
    pub download_without_interruptions: bool,
    pub include_feed: bool,
    pub include_liked: bool,
    pub include_favorites: bool,
    pub earliest_media_reached: Option<i64>,
    pub fully_downloaded: bool,
    pub last_media_id: Option<String>,
    pub last_checked_at: Option<i64>,
    pub last_job_at: Option<i64>,
    pub last_error: Option<String>,
    pub metadata: serde_json::Value,
    pub created_at: i64,
    pub updated_at: i64,
    pub source: String,
    pub legacy_id: Option<String>,
    pub legacy_raw: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionView {
    pub subscription: Subscription,
    pub total: i64,
    pub done: i64,
    pub pending: i64,
    pub failed: i64,
    pub active: i64,
    pub size_bytes: i64,
    pub latest_media_at: Option<i64>,
}

impl SubscriptionView {
    pub fn progress(&self) -> f32 {
        if self.total <= 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }

    pub fn display_name(&self) -> String {
        match self.subscription.kind {
            SubscriptionKind::User => format!("@{}", self.subscription.name),
            SubscriptionKind::Hashtag => format!("#{}", self.subscription.name),
            SubscriptionKind::Sound => format!("#sound {}", self.subscription.name),
            _ => self.subscription.name.clone(),
        }
    }
}

/// Raw request used by the UI / CLI / importer to create a subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewSubscription {
    pub kind: SubscriptionKind,
    pub name: String,
    pub title: Option<String>,
    pub url: String,
    pub folder_name: Option<String>,
    pub avatar_url: Option<String>,
    pub external_id: Option<String>,
    pub pinned: bool,
    pub auto_update: Option<bool>,
    pub download_without_interruptions: bool,
    pub include_feed: bool,
    pub include_liked: bool,
    pub include_favorites: bool,
    pub metadata: serde_json::Value,
    pub source: String,
    pub legacy_id: Option<String>,
    pub legacy_raw: Option<String>,
}

impl NewSubscription {
    pub fn from_target(target: crate::target::ParsedTarget) -> Self {
        Self {
            kind: target.kind,
            name: target.name,
            title: target.title,
            url: target.url,
            folder_name: None,
            avatar_url: None,
            external_id: None,
            pinned: false,
            auto_update: None,
            download_without_interruptions: false,
            include_feed: target.kind == SubscriptionKind::User,
            include_liked: target.kind == SubscriptionKind::Liked,
            include_favorites: target.kind == SubscriptionKind::Favorites,
            metadata: serde_json::json!({}),
            source: "app".into(),
            legacy_id: None,
            legacy_raw: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MediaStatus {
    Pending,
    Queued,
    Downloading,
    Done,
    Failed,
    Skipped,
}

impl MediaStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "queued" => Self::Queued,
            "downloading" | "running" | "in_progress" => Self::Downloading,
            "done" | "downloaded" | "complete" | "completed" | "finished" | "success" => Self::Done,
            "failed" | "error" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => Self::Pending,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Pending => "Ожидает",
            Self::Queued => "В очереди",
            Self::Downloading => "Скачивается",
            Self::Done => "Готово",
            Self::Failed => "Ошибка",
            Self::Skipped => "Пропущено",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaStats {
    #[serde(default)]
    pub views: i64,
    #[serde(default)]
    pub likes: i64,
    #[serde(default)]
    pub comments: i64,
    #[serde(default)]
    pub shares: i64,
    #[serde(default)]
    pub saves: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaItem {
    pub id: String,
    pub subscription_id: String,
    pub platform_id: String,
    pub kind: String,
    pub web_url: String,
    pub title: String,
    pub description: String,
    pub create_time: Option<i64>,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub author_nickname: Option<String>,
    pub music_id: Option<String>,
    pub music_title: Option<String>,
    pub music_author: Option<String>,
    pub duration_ms: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub file_path: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<i64>,
    pub resolution: Option<String>,
    pub has_watermark: bool,
    pub watermark_removed: bool,
    pub captions_saved: bool,
    pub is_favorite: bool,
    pub status: MediaStatus,
    pub progress: f64,
    pub downloaded_bytes: i64,
    pub total_bytes: Option<i64>,
    pub speed_bps: Option<i64>,
    pub error: Option<String>,
    pub metadata: serde_json::Value,
    pub downloaded_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub subscription_name: Option<String>,
    pub subscription_title: Option<String>,
    pub subscription_kind: Option<SubscriptionKind>,
}

impl MediaItem {
    pub fn display_title(&self) -> &str {
        if !self.description.trim().is_empty() {
            self.description.trim()
        } else if !self.title.trim().is_empty() {
            self.title.trim()
        } else {
            &self.platform_id
        }
    }

    pub fn exists_on_disk(&self) -> bool {
        self.file_path
            .as_ref()
            .map(|p| std::path::Path::new(p).is_file())
            .unwrap_or(false)
    }

    pub fn duration_label(&self) -> String {
        let secs = self.duration_ms.unwrap_or(0) / 1000;
        if secs <= 0 {
            String::new()
        } else {
            format!("{}:{:02}", secs / 60, secs % 60)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MediaQuery {
    pub subscription_id: Option<String>,
    pub search: String,
    pub status: Option<MediaStatus>,
    pub kind: Option<String>,
    pub favorites_only: bool,
    pub sort: MediaSort,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MediaSort {
    Newest,
    Oldest,
    RecentlyDownloaded,
    Largest,
    #[default]
    DefaultOrder,
}

// ---------------------------------------------------------------------------
// Queue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Sync,
    Download,
    Watermark,
    RefreshMeta,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Download => "download",
            Self::Watermark => "watermark",
            Self::RefreshMeta => "refresh_meta",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "download" => Self::Download,
            "watermark" => Self::Watermark,
            "refresh_meta" => Self::RefreshMeta,
            _ => Self::Sync,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Sync => "Обновление подписки",
            Self::Download => "Загрузка",
            Self::Watermark => "Удаление водяного знака",
            Self::RefreshMeta => "Обновление метаданных",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Queued,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Queued => "В очереди",
            Self::Running => "Выполняется",
            Self::Done => "Готово",
            Self::Failed => "Ошибка",
            Self::Cancelled => "Отменено",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueueJob {
    pub id: i64,
    pub subscription_id: Option<String>,
    pub media_id: Option<String>,
    pub kind: JobKind,
    pub target_url: Option<String>,
    pub priority: i64,
    pub state: JobState,
    pub attempts: i64,
    pub max_attempts: i64,
    pub worker_id: Option<String>,
    pub lease_until: Option<i64>,
    pub progress: f64,
    pub downloaded_bytes: i64,
    pub total_bytes: Option<i64>,
    pub speed_bps: i64,
    pub message: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    // Joined display fields (not persisted on the queue row).
    pub display_title: Option<String>,
    pub subscription_name: Option<String>,
    pub subscription_kind: Option<SubscriptionKind>,
    pub cover_url: Option<String>,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QueueStats {
    pub queued: i64,
    pub running: i64,
    pub done: i64,
    pub failed: i64,
    pub cancelled: i64,
    pub speed_bps: i64,
}

// ---------------------------------------------------------------------------
// Stats / dashboard
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardStats {
    pub subscriptions: i64,
    pub pinned: i64,
    pub media_total: i64,
    pub media_done: i64,
    pub media_pending: i64,
    pub media_failed: i64,
    pub storage_bytes: i64,
    pub downloaded_bytes: i64,
    pub auto_update_mode: AutoUpdateMode,
    pub last_checked_at: Option<i64>,
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoUpdateMode {
    Disabled,
    Pinned,
    All,
}

impl Default for AutoUpdateMode {
    fn default() -> Self {
        Self::Pinned
    }
}

impl AutoUpdateMode {
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Disabled => "Выключено",
            Self::Pinned => "Только закреплённые",
            Self::All => "Все подписки",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Best,
    P1080,
    P720,
    P480,
    P360,
}

impl Default for Quality {
    fn default() -> Self {
        Self::Best
    }
}

impl Quality {
    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Best => "Максимальное",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::P360 => "360p",
        }
    }

    pub fn max_height(self) -> Option<u32> {
        match self {
            Self::Best => None,
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
            Self::P360 => Some(360),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Ru,
    En,
    De,
    Fr,
    Ar,
}

impl Language {
    pub const ALL: [Language; 5] = [
        Language::Ru,
        Language::En,
        Language::De,
        Language::Fr,
        Language::Ar,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Ar => "ar",
        }
    }

    /// Name of the language in that language (shown in the picker).
    pub fn native_name(self) -> &'static str {
        match self {
            Self::Ru => "Русский",
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::Ar => "العربية",
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Self::Ar)
    }
}

/// Map a POSIX/BCP-47 locale tag such as `ru_RU.UTF-8`, `de-DE` or `ar_SA`
/// to a supported UI language. Returns `None` for unsupported or neutral
/// locales (`C`, `POSIX`, `es_ES`, …).
pub fn language_from_locale(tag: &str) -> Option<Language> {
    let first = tag
        .trim()
        .trim_matches('"')
        .split(':')
        .next()
        .unwrap_or("")
        .trim();
    if first.is_empty() || first.eq_ignore_ascii_case("C") || first.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    let code = first
        .split(['.', '@', '_', '-'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match code.as_str() {
        "ru" => Some(Language::Ru),
        "en" => Some(Language::En),
        "de" => Some(Language::De),
        "fr" => Some(Language::Fr),
        "ar" => Some(Language::Ar),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn macos_preferred_locale() -> Option<String> {
    use std::process::Command;
    if let Ok(out) = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    // AppleLanguages is an array of BCP-47 tags, e.g. `("ru-RU", "en-RU")`.
    let out = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(start) = line.find('"') {
            let rest = &line[start + 1..];
            if let Some(end) = rest.find('"') {
                let tag = rest[..end].trim();
                if !tag.is_empty() {
                    return Some(tag.to_string());
                }
            }
        }
    }
    None
}

fn detect_system_language_uncached() -> Language {
    #[cfg(windows)]
    {
        // LANGID primary language id (lower 10 bits) from the Windows UI language.
        let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        return match langid & 0x03ff {
            0x19 => Language::Ru,
            0x09 => Language::En,
            0x07 => Language::De,
            0x0c => Language::Fr,
            0x01 => Language::Ar,
            _ => Language::En,
        };
    }
    #[cfg(not(windows))]
    {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(value) = std::env::var(key) {
                let value = value.trim();
                if !value.is_empty() {
                    // An explicitly set but unsupported locale falls back to English.
                    return language_from_locale(value).unwrap_or(Language::En);
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(tag) = macos_preferred_locale() {
            return language_from_locale(&tag).unwrap_or(Language::En);
        }
        Language::En
    }
}

/// UI language used on first launch (or when old settings have no saved
/// language): the OS language if one of the five supported languages matches,
/// otherwise English.
pub fn detect_system_language() -> Language {
    static DETECTED: std::sync::OnceLock<Language> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(detect_system_language_uncached)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Light
    }
}

fn default_workers() -> u8 {
    4
}
fn default_concurrent_subscriptions() -> u8 {
    3
}
fn default_retries() -> u32 {
    3
}
fn default_batch_size() -> i64 {
    1000
}
fn default_interval() -> u32 {
    24
}
fn default_true() -> bool {
    true
}
fn default_hashtag_limit() -> usize {
    1000
}

fn default_auto_update() -> AutoUpdateMode {
    AutoUpdateMode::Pinned
}

fn default_theme() -> ThemeMode {
    ThemeMode::Light
}

fn default_language() -> Language {
    detect_system_language()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub output_dir: PathBuf,
    pub quality: Quality,
    #[serde(default = "default_workers")]
    pub concurrent_workers: u8,
    #[serde(default = "default_retries")]
    pub max_retries: u32,
    #[serde(default = "default_concurrent_subscriptions")]
    pub concurrent_subscriptions: u8,
    #[serde(default = "default_true")]
    pub save_captions: bool,
    #[serde(default = "default_true")]
    pub save_covers: bool,
    #[serde(default = "default_true")]
    pub save_avatars: bool,
    #[serde(default)]
    pub save_metadata_json: bool,
    #[serde(default = "default_true")]
    pub skip_existing: bool,
    #[serde(default = "default_auto_update")]
    pub auto_update: AutoUpdateMode,
    #[serde(default = "default_interval")]
    pub auto_update_interval_hours: u32,
    #[serde(default = "default_batch_size")]
    pub batch_size: i64,
    #[serde(default)]
    pub cookies_file: Option<String>,
    /// yt-dlp browser name: chrome, chromium, edge, firefox, brave, safari, opera, vivaldi.
    #[serde(default)]
    pub cookies_browser: Option<String>,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub ytdlp_path: Option<String>,
    #[serde(default)]
    pub ffmpeg_path: Option<String>,
    /// 0 means "not set yet" (resolved to a platform-specific default on first launch).
    #[serde(default)]
    pub output_dir_initialized: bool,
    #[serde(default = "default_theme")]
    pub theme: ThemeMode,
    #[serde(default = "default_language")]
    pub language: Language,
    /// Maximum number of items a single hashtag (browser-backed) scan collects.
    #[serde(default = "default_hashtag_limit")]
    pub hashtag_scan_limit: usize,
    /// Remove watermark automatically right after a successful download.
    #[serde(default)]
    pub auto_remove_watermark: bool,
    /// Keep the desktop window in the background (used by the UI layer).
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: PathBuf::new(),
            quality: Quality::Best,
            concurrent_workers: default_workers(),
            max_retries: default_retries(),
            concurrent_subscriptions: default_concurrent_subscriptions(),
            save_captions: true,
            save_covers: true,
            save_avatars: true,
            save_metadata_json: false,
            skip_existing: true,
            auto_update: AutoUpdateMode::Pinned,
            auto_update_interval_hours: default_interval(),
            batch_size: default_batch_size(),
            cookies_file: None,
            cookies_browser: None,
            proxy: None,
            ytdlp_path: None,
            ffmpeg_path: None,
            output_dir_initialized: false,
            theme: ThemeMode::Light,
            language: default_language(),
            hashtag_scan_limit: default_hashtag_limit(),
            auto_remove_watermark: false,
            close_to_tray: true,
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.concurrent_workers = self.concurrent_workers.clamp(1, 16);
        self.concurrent_subscriptions = self.concurrent_subscriptions.clamp(1, 8);
        self.max_retries = self.max_retries.clamp(1, 10);
        self.auto_update_interval_hours = self.auto_update_interval_hours.clamp(1, 24 * 30);
        self.batch_size = self.batch_size.clamp(50, 100_000);
        self.hashtag_scan_limit = self.hashtag_scan_limit.clamp(20, 20_000);
        self
    }
}

// ---------------------------------------------------------------------------
// Import / export
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOptions {
    /// Import subscriptions found in the file.
    #[serde(default = "default_true")]
    pub import_subscriptions: bool,
    /// Import media rows when the legacy media table can be mapped.
    #[serde(default = "default_true")]
    pub import_media: bool,
    /// Scan the folder next to the database for already downloaded files.
    #[serde(default = "default_true")]
    pub link_existing_files: bool,
    /// Move linked legacy files into TikLoad's output directory and rename them
    /// (and their subscription folders) to TikLoad's standard layout.
    #[serde(default)]
    pub adopt_files: bool,
    /// Legacy 4K Tokkit output folder to index. Defaults to the database's parent directory.
    #[serde(default)]
    pub source_dir: Option<PathBuf>,
    /// Start syncing imported subscriptions right after import.
    #[serde(default)]
    pub queue_sync: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            import_subscriptions: true,
            import_media: true,
            link_existing_files: true,
            adopt_files: false,
            source_dir: None,
            queue_sync: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImportSourceKind {
    TokkitSqlite,
    TokkitJson,
    TokkitCsv,
    TikLoadJson,
    TikLoadBackup,
    #[default]
    Unknown,
}

impl ImportSourceKind {
    pub fn label_ru(&self) -> &'static str {
        match self {
            Self::TokkitSqlite => "База 4K Tokkit (SQLite)",
            Self::TokkitJson => "Экспорт подписок 4K Tokkit (JSON)",
            Self::TokkitCsv => "Экспорт подписок 4K Tokkit (CSV)",
            Self::TikLoadJson => "Подписки TikLoad (JSON)",
            Self::TikLoadBackup => "Резервная копия TikLoad (SQLite)",
            Self::Unknown => "Неизвестный формат",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LegacyTableInfo {
    pub name: String,
    pub row_count: i64,
    pub columns: Vec<String>,
    pub role: String,
    pub mapped_columns: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportPreview {
    pub source_kind: ImportSourceKind,
    pub path: String,
    pub file_size: i64,
    pub subscriptions_found: i64,
    pub media_found: i64,
    pub tables: Vec<LegacyTableInfo>,
    pub detected_columns: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub can_import: bool,
    pub source_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportSummary {
    pub source_kind: ImportSourceKind,
    pub subscriptions_added: i64,
    pub subscriptions_updated: i64,
    pub subscriptions_skipped: i64,
    pub media_added: i64,
    pub media_updated: i64,
    #[serde(default)]
    pub media_skipped: i64,
    pub files_linked: i64,
    #[serde(default)]
    pub files_moved: i64,
    pub files_failed: i64,
    pub warnings: Vec<String>,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportHistoryEntry {
    pub id: i64,
    pub source_path: String,
    pub source_kind: String,
    pub imported_at: i64,
    pub subscriptions_added: i64,
    pub subscriptions_updated: i64,
    pub media_added: i64,
    pub files_linked: i64,
    pub files_moved: i64,
    pub summary: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExportSummary {
    pub subscriptions: i64,
    pub media: i64,
    pub path: String,
}

// ---------------------------------------------------------------------------
// Remote extraction models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RemoteMedia {
    pub platform_id: String,
    pub kind: String,
    pub web_url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub create_time: Option<i64>,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub author_nickname: Option<String>,
    pub author_avatar: Option<String>,
    pub music_id: Option<String>,
    pub music_title: Option<String>,
    pub music_author: Option<String>,
    pub duration_ms: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub cover_url: Option<String>,
    pub stats: MediaStats,
    #[serde(default)]
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RemoteProfile {
    pub title: Option<String>,
    pub avatar_url: Option<String>,
    pub external_id: Option<String>,
    pub nickname: Option<String>,
    pub bio: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtractionResult {
    pub profile: RemoteProfile,
    pub items: Vec<RemoteMedia>,
    /// True when the provider enumerated the whole feed; false when a limit stopped it.
    pub complete: bool,
    pub provider: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// UI-facing events and requests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EngineEvent {
    /// Something visible changed; UI should refresh the snapshot.
    Changed {
        scope: ChangeScope,
    },
    Toast {
        level: ToastLevel,
        message: String,
    },
    /// Progress of a single job in the queue.
    JobProgress {
        job_id: i64,
        progress: f64,
        downloaded_bytes: i64,
        total_bytes: Option<i64>,
        speed_bps: i64,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChangeScope {
    Subscriptions,
    Library,
    Queue,
    Stats,
    Import,
    Settings,
    Account,
    All,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WatermarkResult {
    pub processed: i64,
    pub failed: i64,
    pub errors: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_detection_maps_supported_languages() {
        assert_eq!(language_from_locale("ru_RU.UTF-8"), Some(Language::Ru));
        assert_eq!(language_from_locale("en-US"), Some(Language::En));
        assert_eq!(language_from_locale("de_DE@euro"), Some(Language::De));
        assert_eq!(language_from_locale("fr_FR.UTF-8"), Some(Language::Fr));
        assert_eq!(language_from_locale("ar_SA"), Some(Language::Ar));
        assert_eq!(language_from_locale("de_DE:en_US"), Some(Language::De));
        // Unsupported and neutral locales are not mapped; callers fall back to English.
        assert_eq!(language_from_locale("es_ES.UTF-8"), None);
        assert_eq!(language_from_locale("ja_JP"), None);
        assert_eq!(language_from_locale("C"), None);
        assert_eq!(language_from_locale("POSIX"), None);
        assert_eq!(language_from_locale(""), None);
    }
}
