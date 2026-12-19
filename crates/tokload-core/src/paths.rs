//! Cross-platform application paths. All persistent state lives in one data
//! directory so backups, migrations and multi-instance setups stay simple.

use anyhow::{Context, Result};
use directories::ProjectDirs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub cache_dir: PathBuf,
    pub covers_dir: PathBuf,
    pub avatars_dir: PathBuf,
    pub tools_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub browser_profile_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub default_output_dir: PathBuf,
}

impl AppPaths {
    /// Standard per-user locations, or `TIKLOAD_HOME` for portable/headless use.
    pub fn discover() -> Result<Self> {
        let data_dir = if let Ok(home) = std::env::var("TIKLOAD_HOME") {
            let trimmed = home.trim();
            anyhow::ensure!(!trimmed.is_empty(), "TIKLOAD_HOME is empty");
            PathBuf::from(trimmed)
        } else {
            let dirs = ProjectDirs::from("com", "TikLoad", "TikLoad")
                .context("cannot determine the user data directory")?;
            dirs.data_dir().to_path_buf()
        };

        let default_output_dir = if let Ok(dir) = std::env::var("TIKLOAD_OUTPUT_DIR") {
            PathBuf::from(dir)
        } else {
            let dirs = directories::UserDirs::new();
            dirs.map(|d| d.home_dir().join("Downloads").join("TikLoad"))
                .unwrap_or_else(|| data_dir.join("Downloads"))
        };

        Ok(Self::with_output(data_dir, default_output_dir))
    }

    pub fn with_output(
        data_dir: impl Into<PathBuf>,
        default_output_dir: impl Into<PathBuf>,
    ) -> Self {
        let data_dir = data_dir.into();
        let cache_dir = data_dir.join("cache");
        Self {
            db_path: data_dir.join("tikload.sqlite"),
            covers_dir: cache_dir.join("covers"),
            avatars_dir: cache_dir.join("avatars"),
            tools_dir: data_dir.join("tools"),
            logs_dir: data_dir.join("logs"),
            temp_dir: cache_dir.join("tmp"),
            browser_profile_dir: data_dir.join("browser-profile"),
            backups_dir: data_dir.join("backups"),
            cache_dir,
            default_output_dir: default_output_dir.into(),
            data_dir,
        }
    }

    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.cache_dir,
            &self.covers_dir,
            &self.avatars_dir,
            &self.tools_dir,
            &self.logs_dir,
            &self.temp_dir,
            &self.backups_dir,
        ] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create directory {}", dir.display()))?;
        }
        Ok(())
    }

    /// Managed TikTok account session (JSON with cookies, permissions 0600).
    pub fn account_file(&self) -> PathBuf {
        self.data_dir.join("tiktok-account.json")
    }

    /// Netscape cookies.txt generated from the managed account session for yt-dlp.
    pub fn account_cookies_file(&self) -> PathBuf {
        self.data_dir.join("tiktok-account-cookies.txt")
    }

    pub fn ytdlp_binary_name() -> &'static str {
        if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        }
    }

    pub fn ffmpeg_binary_name() -> &'static str {
        if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        }
    }

    pub fn managed_ytdlp(&self) -> PathBuf {
        self.tools_dir.join(Self::ytdlp_binary_name())
    }

    pub fn managed_ffmpeg(&self) -> PathBuf {
        self.tools_dir.join(Self::ffmpeg_binary_name())
    }

    pub fn cover_path(&self, key: &str) -> PathBuf {
        self.covers_dir
            .join(format!("{}.jpg", safe_file_component(key, 96)))
    }

    pub fn avatar_path(&self, key: &str) -> PathBuf {
        self.avatars_dir
            .join(format!("{}.img", safe_file_component(key, 96)))
    }
}

/// Turn an arbitrary string into a portable single path component.
pub fn safe_file_component(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for ch in input.chars() {
        let mapped = match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        };
        if mapped == '_' {
            if last_underscore {
                continue;
            }
            last_underscore = true;
        } else {
            last_underscore = false;
        }
        out.push(mapped);
        if out.chars().count() >= max_chars {
            break;
        }
    }
    let cleaned = out
        .trim()
        .trim_matches('.')
        .trim_matches('_')
        .trim()
        .to_string();
    if cleaned.is_empty() {
        "untitled".to_string()
    } else {
        cleaned
    }
}

pub fn sanitize_folder_name(kind: crate::models::SubscriptionKind, name: &str) -> String {
    use crate::models::SubscriptionKind::*;
    let raw = match kind {
        User => format!("@{}", name.trim_start_matches('@')),
        Hashtag => format!("#{}", name.trim_start_matches('#')),
        Sound => format!("sound_{}", name),
        Video => format!("video_{}", name),
        Collection => format!("collection_{}", name),
        Liked => format!("liked_{}", name),
        Favorites => format!("favorites_{}", name),
        Trending => format!("trending_{}", name),
    };
    safe_file_component(&raw, 80)
}

pub fn path_contains_platform_id(path: &Path, platform_id: &str) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.contains(platform_id) {
        return true;
    }
    // Some tools truncate or reformat names; compare the longest digit run.
    let digits: String = platform_id.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 12 {
        if let Some(run) = name
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| s.len() >= 12)
            .max_by_key(|s| s.len())
        {
            return run == digits;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_components_strip_bad_chars() {
        assert_eq!(safe_file_component("a/b:c*d?", 20), "a_b_c_d");
        assert_eq!(safe_file_component("  ..hello.. ", 20), "hello");
        assert_eq!(safe_file_component("", 20), "untitled");
        assert_eq!(safe_file_component(&"x".repeat(100), 10), "xxxxxxxxxx");
    }

    #[test]
    fn folder_names_keep_prefixes() {
        use crate::models::SubscriptionKind::*;
        assert_eq!(sanitize_folder_name(User, "@tiktok"), "@tiktok");
        assert_eq!(sanitize_folder_name(User, "tiktok"), "@tiktok");
        assert_eq!(sanitize_folder_name(Hashtag, "funny"), "#funny");
        assert_eq!(sanitize_folder_name(Sound, "123"), "sound_123");
    }
}
