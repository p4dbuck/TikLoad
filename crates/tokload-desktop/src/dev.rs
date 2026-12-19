//! Development/QA harness driven by environment variables. It lets CI and
//! maintainers capture native screenshots of any page or modal without
//! touching the real user data directory:
//!
//! ```text
//! TIKLOAD_HOME=/tmp/ui TIKLOAD_UI_PAGE=library TIKLOAD_SCREENSHOT=/tmp/shot.png \
//!   TIKLOAD_UI_EXIT=1 cargo run -p tokload-desktop
//! ```
//!
//! `TIKLOAD_UI_PAGE`: dashboard | subscriptions | library | queue | account | import | settings
//! `TIKLOAD_UI_LANG=ru|en|de|fr|ar` switches the UI language before capture
//! `TIKLOAD_UI_DETAIL=1` opens the first subscription (use with subscriptions page)
//! `TIKLOAD_UI_ADOPT=1` enables moving/renaming legacy files during automated import
//! `TIKLOAD_UI_INSTALL_TOOLS=1` clicks the one-click install for missing yt-dlp/FFmpeg
//! `TIKLOAD_UI_MODAL=add|media` opens a modal after the page has loaded
//! `TIKLOAD_UI_THEME=dark|light` switches the theme before capture
//! `TIKLOAD_SCREENSHOT=/path/shot.png` saves a PNG and (with TIKLOAD_UI_EXIT=1) quits.

use crate::app::{Page, TikLoadApp};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokload_core::ThemeMode;

pub struct DevHarness {
    pub screenshot: PathBuf,
    pub at: Duration,
    pub exit: bool,
    pub requested: bool,
    pub applied: bool,
    pub detail: bool,
    pub modal: Option<String>,
    pub import_file: Option<PathBuf>,
    pub import_started: bool,
    pub do_import: bool,
    pub adopt: bool,
    pub import_triggered: bool,
    pub install_tools: bool,
    pub install_tools_started: bool,
}

impl DevHarness {
    pub fn from_env() -> Option<Self> {
        let screenshot = std::env::var_os("TIKLOAD_SCREENSHOT").map(PathBuf::from)?;
        let at = std::env::var("TIKLOAD_UI_AT")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1.6);
        Some(Self {
            screenshot,
            at: Duration::from_secs_f32(at.max(0.2)),
            exit: std::env::var("TIKLOAD_UI_EXIT")
                .map(|v| v == "1" || v == "true")
                .unwrap_or(false),
            requested: false,
            applied: false,
            detail: std::env::var("TIKLOAD_UI_DETAIL")
                .map(|v| !v.is_empty() && v != "0")
                .unwrap_or(false),
            modal: std::env::var("TIKLOAD_UI_MODAL")
                .ok()
                .filter(|v| !v.is_empty()),
            import_file: std::env::var_os("TIKLOAD_UI_IMPORT_FILE").map(PathBuf::from),
            import_started: false,
            do_import: std::env::var("TIKLOAD_UI_DO_IMPORT")
                .map(|v| v == "1" || v == "true")
                .unwrap_or(false),
            adopt: std::env::var("TIKLOAD_UI_ADOPT")
                .map(|v| v == "1" || v == "true")
                .unwrap_or(false),
            import_triggered: false,
            install_tools: std::env::var("TIKLOAD_UI_INSTALL_TOOLS")
                .map(|v| v == "1" || v == "true")
                .unwrap_or(false),
            install_tools_started: false,
        })
    }
}

pub fn apply(app: &mut TikLoadApp, harness: &mut DevHarness) {
    if !harness.applied {
        if let Ok(page) = std::env::var("TIKLOAD_UI_PAGE") {
            app.page = match page.to_lowercase().as_str() {
                "subscriptions" => Page::Subscriptions,
                "library" => Page::Library,
                "queue" => Page::Queue,
                "import" => Page::Import,
                "settings" => Page::Settings,
                "account" => Page::Account,
                _ => Page::Dashboard,
            };
        }
        if let Ok(lang) = std::env::var("TIKLOAD_UI_LANG") {
            let lang = match lang.to_lowercase().as_str() {
                "en" => tokload_core::Language::En,
                "de" => tokload_core::Language::De,
                "fr" => tokload_core::Language::Fr,
                "ar" => tokload_core::Language::Ar,
                _ => tokload_core::Language::Ru,
            };
            if app.engine.settings().language != lang {
                app.set_language(lang);
                app.settings_ui.dirty = false;
            }
        }
        if let Ok(theme) = std::env::var("TIKLOAD_UI_THEME") {
            let mode = if theme.eq_ignore_ascii_case("dark") {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            let mut s = app.engine.settings();
            s.theme = mode;
            let _ = app.engine.update_settings(s, true);
            app.settings_ui.draft.theme = mode;
            app.applied_theme = None;
        }
        if harness.detail {
            if let Some(first) = app.data.subscriptions.first() {
                app.subs_ui.detail_id = Some(first.subscription.id.clone());
            }
        }
        if let Some(modal) = harness.modal.clone() {
            match modal.as_str() {
                "add" => {
                    app.add_dialog.open = true;
                    app.add_dialog.focus_pending = true;
                }
                "media" => {
                    let item = app
                        .engine
                        .pool
                        .get()
                        .ok()
                        .and_then(|conn| {
                            tokload_core::store::list_media(
                                &conn,
                                &tokload_core::MediaQuery {
                                    limit: 1,
                                    ..Default::default()
                                },
                            )
                            .ok()
                        })
                        .and_then(|v| v.into_iter().next());
                    if let Some(item) = item {
                        app.media_modal = Some(item);
                    }
                }
                _ => {}
            }
        }
        app.settings_ui.dirty = false;
        app.data_dirty = true;
        harness.applied = true;
    }
}

pub fn tick(
    app: &mut TikLoadApp,
    ctx: &eframe::egui::Context,
    harness: &mut DevHarness,
    started: Instant,
) {
    if harness.requested {
        ctx.request_repaint_after(Duration::from_millis(80));
        return;
    }
    // Optional one-click dependency installation before capturing the settings page.
    if harness.install_tools {
        if !harness.install_tools_started {
            harness.install_tools_started = true;
            app.navigate(Page::Settings);
            app.install_missing_tools();
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if app.settings_ui.installing_ytdlp || app.settings_ui.installing_ffmpeg {
            ctx.request_repaint_after(Duration::from_millis(160));
            return;
        }
    }
    // Optional automated import: open the import page, inspect a file, and
    // optionally run the import before taking the screenshot.
    if let Some(path) = harness.import_file.clone() {
        if !harness.import_started {
            harness.import_started = true;
            app.navigate(Page::Import);
            app.set_import_path(path);
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if app.import.inspecting {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        if harness.adopt
            && app.import.preview.is_some()
            && app.import.result.is_none()
            && !app.import.options.adopt_files
        {
            app.import.options.adopt_files = true;
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if harness.do_import
            && app.import.preview.is_some()
            && app.import.result.is_none()
            && !harness.import_triggered
        {
            harness.import_triggered = true;
            app.start_import();
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
        if app.import.importing {
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
    }
    if started.elapsed() < harness.at || !app.first_refresh_done {
        ctx.request_repaint_after(Duration::from_millis(80));
        return;
    }
    harness.requested = true;
    let path = harness.screenshot.clone();
    let exit = harness.exit;
    let ctx_clone = ctx.clone();
    ctx.request_screenshot(move |image| {
        let [w, h] = image.size();
        let raw = image.as_raw().to_vec();
        if let Some(buffer) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(err) = buffer.save(&path) {
                eprintln!("TIKLOAD_SCREENSHOT save failed: {err}");
            } else {
                eprintln!("TIKLOAD_SCREENSHOT saved {}x{} to {}", w, h, path.display());
            }
        }
        if exit {
            ctx_clone.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(0);
        }
    });
}
