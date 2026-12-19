//! Application shell: state, event pump, sidebar, overlays and shared actions.

use crate::i18n::{self, tf};
use crate::theme::*;
use crate::thumbs::Thumbs;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Order, Rect,
    Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use tokload_core::{
    ChangeScope, DashboardStats, Engine, EngineEvent, ImportHistoryEntry, ImportOptions,
    ImportPreview, ImportSummary, JobState, Language, MediaItem, MediaQuery, MediaSort,
    MediaStatus, QueueJob, QueueStats, Settings, SubscriptionKind, SubscriptionView, ThemeMode,
    TikTokAccount, ToastLevel,
};

// ---------------------------------------------------------------------------
// State types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Subscriptions,
    Library,
    Queue,
    Account,
    Import,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibFilter {
    #[default]
    All,
    Done,
    Active,
    Failed,
    Favorites,
}

impl LibFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => crate::i18n::t("Все"),
            Self::Done => crate::i18n::t("Готовые"),
            Self::Active => crate::i18n::t("В работе"),
            Self::Failed => crate::i18n::t("Ошибки"),
            Self::Favorites => crate::i18n::t("Избранное"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailFilter {
    All,
    Done,
    Pending,
    Failed,
    Photos,
    Favorites,
}

impl DetailFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => crate::i18n::t("Все"),
            Self::Done => crate::i18n::t("Готовые"),
            Self::Pending => crate::i18n::t("Ожидают"),
            Self::Failed => crate::i18n::t("Ошибки"),
            Self::Photos => crate::i18n::t("Фото"),
            Self::Favorites => crate::i18n::t("Избранное"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortChoice {
    Newest,
    Oldest,
    Downloaded,
    Largest,
}

impl SortChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => crate::i18n::t("Сначала новые"),
            Self::Oldest => crate::i18n::t("Сначала старые"),
            Self::Downloaded => crate::i18n::t("Недавно скачанные"),
            Self::Largest => crate::i18n::t("Самые большие"),
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Newest => Self::Oldest,
            Self::Oldest => Self::Downloaded,
            Self::Downloaded => Self::Largest,
            Self::Largest => Self::Newest,
        }
    }
    pub fn sort(self) -> MediaSort {
        match self {
            Self::Newest => MediaSort::Newest,
            Self::Oldest => MediaSort::Oldest,
            Self::Downloaded => MediaSort::RecentlyDownloaded,
            Self::Largest => MediaSort::Largest,
        }
    }
}

pub struct AddDialogState {
    pub open: bool,
    pub input: String,
    pub uninterrupted: bool,
    pub pinned: bool,
    pub focus_pending: bool,
}

impl Default for AddDialogState {
    fn default() -> Self {
        Self {
            open: false,
            input: String::new(),
            uninterrupted: false,
            pinned: true,
            focus_pending: false,
        }
    }
}

pub enum ConfirmAction {
    DeleteSubscription(String),
    DeleteMedia(String),
    ClearFinished,
    LogoutAccount,
}

pub struct ConfirmState {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub danger: bool,
    pub delete_files: bool,
    pub action: ConfirmAction,
}

pub struct ImportUiState {
    pub path: Option<PathBuf>,
    pub preview: Option<ImportPreview>,
    pub preview_error: Option<String>,
    pub inspecting: bool,
    pub options: ImportOptions,
    pub importing: bool,
    pub result: Option<ImportSummary>,
    pub result_error: Option<String>,
}

impl Default for ImportUiState {
    fn default() -> Self {
        Self {
            path: None,
            preview: None,
            preview_error: None,
            inspecting: false,
            options: ImportOptions::default(),
            importing: false,
            result: None,
            result_error: None,
        }
    }
}

pub struct SettingsUiState {
    pub draft: Settings,
    pub dirty: bool,
    pub installing_ytdlp: bool,
    pub installing_ffmpeg: bool,
    pub ytdlp_version: Option<String>,
    pub ffmpeg_version: Option<String>,
    pub tool_refresh_at: Instant,
}

pub struct SubsUiState {
    pub search: String,
    pub kind_filter: Option<SubscriptionKind>,
    pub detail_id: Option<String>,
    pub detail_filter: DetailFilter,
    pub detail_search: String,
}

#[derive(Default)]
pub struct LibraryUiState {
    pub search: String,
    pub filter: LibFilter,
    pub sort: SortChoice,
}

impl Default for SortChoice {
    fn default() -> Self {
        Self::Newest
    }
}

pub struct AccountUiState {
    pub username_input: String,
    pub login_in_progress: bool,
    pub login_cancel: Option<CancellationToken>,
    pub checking: bool,
    pub check_result: Option<bool>,
    pub last_error: Option<String>,
}

impl Default for AccountUiState {
    fn default() -> Self {
        Self {
            username_input: String::new(),
            login_in_progress: false,
            login_cancel: None,
            checking: false,
            check_result: None,
            last_error: None,
        }
    }
}

#[derive(Debug)]
pub struct ToastState {
    pub level: ToastLevel,
    pub message: String,
    pub created: Instant,
}

pub enum AppTask {
    Inspected(Result<ImportPreview, String>),
    Imported(Result<ImportSummary, String>),
    Notice(Result<String, String>),
    YtdlpInstalled(Result<String, String>),
    FfmpegInstalled(Result<String, String>),
    AccountLogin(Result<TikTokAccount, String>),
    AccountChecked(Result<bool, String>),
}

pub struct DashboardUiState {
    pub quick_input: String,
    pub quick_error: Option<String>,
}

impl Default for DashboardUiState {
    fn default() -> Self {
        Self {
            quick_input: String::new(),
            quick_error: None,
        }
    }
}

pub struct AppData {
    pub stats: DashboardStats,
    pub queue_stats: QueueStats,
    pub subscriptions: Vec<SubscriptionView>,
    pub library: Vec<MediaItem>,
    pub jobs: Vec<QueueJob>,
    pub history: Vec<ImportHistoryEntry>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            stats: DashboardStats::default(),
            queue_stats: QueueStats::default(),
            subscriptions: Vec::new(),
            library: Vec::new(),
            jobs: Vec::new(),
            history: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------

pub struct TikLoadApp {
    pub engine: Arc<Engine>,
    pub rt: tokio::runtime::Handle,
    pub ctx: Context,
    pub thumbs: Thumbs,
    pub page: Page,
    pub data: AppData,
    pub data_dirty: bool,
    pub events: tokio::sync::broadcast::Receiver<EngineEvent>,
    pub add_dialog: AddDialogState,
    pub confirm: Option<ConfirmState>,
    pub media_modal: Option<MediaItem>,
    pub toast: Option<ToastState>,
    pub import: ImportUiState,
    pub settings_ui: SettingsUiState,
    pub subs_ui: SubsUiState,
    pub library_ui: LibraryUiState,
    pub dashboard_ui: DashboardUiState,
    pub account_ui: AccountUiState,
    pub queue_show_finished: bool,
    pub task_tx: Sender<AppTask>,
    pub task_rx: Receiver<AppTask>,
    pub applied_theme: Option<ThemeMode>,
    pub last_tick: Instant,
    pub started: Instant,
    pub dev: Option<crate::dev::DevHarness>,
    pub first_refresh_done: bool,
}

impl TikLoadApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Arc<Engine>,
        rt: tokio::runtime::Handle,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        install_fonts(&ctx);
        let settings = engine.settings();
        i18n::set_language(settings.language);
        apply_theme(&ctx, settings.theme);
        let (task_tx, task_rx) = mpsc::channel();
        let thumbs = Thumbs::new(rt.clone(), engine.http());
        let events = engine.subscribe();

        // Wake the UI immediately whenever the engine emits events.
        {
            let mut wake_rx = engine.subscribe();
            let wake_ctx = ctx.clone();
            rt.spawn(async move {
                loop {
                    match wake_rx.recv().await {
                        Ok(_) => wake_ctx.request_repaint(),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            wake_ctx.request_repaint()
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
        }

        let mut app = Self {
            engine,
            rt,
            ctx,
            thumbs,
            page: Page::Dashboard,
            data: AppData::default(),
            data_dirty: true,
            events,
            add_dialog: AddDialogState::default(),
            confirm: None,
            media_modal: None,
            toast: None,
            import: ImportUiState::default(),
            settings_ui: SettingsUiState {
                draft: settings.clone(),
                dirty: false,
                installing_ytdlp: false,
                installing_ffmpeg: false,
                ytdlp_version: None,
                ffmpeg_version: None,
                tool_refresh_at: Instant::now() - Duration::from_secs(10),
            },
            subs_ui: SubsUiState {
                search: String::new(),
                kind_filter: None,
                detail_id: None,
                detail_filter: DetailFilter::All,
                detail_search: String::new(),
            },
            library_ui: LibraryUiState::default(),
            dashboard_ui: DashboardUiState::default(),
            account_ui: AccountUiState::default(),
            queue_show_finished: false,
            task_tx,
            task_rx,
            applied_theme: Some(settings.theme),
            last_tick: Instant::now(),
            started: Instant::now(),
            dev: crate::dev::DevHarness::from_env(),
            first_refresh_done: false,
        };
        app.refresh_data();
        app.refresh_tool_versions();
        if let Some(acc) = app.engine.account() {
            app.account_ui.username_input = acc.username;
        }
        if let Some(mut harness) = app.dev.take() {
            crate::dev::apply(&mut app, &mut harness);
            app.dev = Some(harness);
            app.data_dirty = true;
        }
        app
    }

    pub fn toast(&mut self, level: ToastLevel, message: impl Into<String>) {
        self.toast = Some(ToastState {
            level,
            message: message.into(),
            created: Instant::now(),
        });
    }

    pub fn refresh_tool_versions(&mut self) {
        let settings = self.engine.settings();
        self.settings_ui.ytdlp_version =
            tokload_core::extract::ytdlp::locate_ytdlp(&self.engine.paths, &settings)
                .map(|p| p.to_string_lossy().to_string());
        self.settings_ui.ffmpeg_version =
            tokload_core::extract::ytdlp::locate_ffmpeg(&self.engine.paths, &settings)
                .map(|p| p.to_string_lossy().to_string());
        self.settings_ui.tool_refresh_at = Instant::now();
    }

    pub fn spawn_task<F>(&self, fut: F)
    where
        F: std::future::Future<Output = AppTask> + Send + 'static,
    {
        let tx = self.task_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = fut.await;
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn navigate(&mut self, page: Page) {
        self.page = page;
        self.data_dirty = true;
    }

    // -----------------------------------------------------------------------
    // Event pump and data refresh
    // -----------------------------------------------------------------------

    fn drain_events(&mut self) {
        loop {
            match self.events.try_recv() {
                Ok(EngineEvent::Changed { scope }) => {
                    self.data_dirty = true;
                    if matches!(scope, ChangeScope::Settings | ChangeScope::All) {
                        let latest = self.engine.settings();
                        if !self.settings_ui.dirty {
                            self.settings_ui.draft = latest.clone();
                        }
                        if self.applied_theme != Some(latest.theme) {
                            // theme is applied in ui()
                        }
                    }
                }
                Ok(EngineEvent::Toast { level, message }) => {
                    self.toast(level, i18n::backend_text(&message));
                }
                Ok(EngineEvent::JobProgress {
                    job_id,
                    progress,
                    downloaded_bytes,
                    total_bytes,
                    speed_bps,
                }) => {
                    if let Some(job) = self.data.jobs.iter_mut().find(|j| j.id == job_id) {
                        job.progress = progress;
                        job.downloaded_bytes = downloaded_bytes;
                        job.total_bytes = total_bytes.or(job.total_bytes);
                        job.speed_bps = speed_bps;
                        job.state = JobState::Running;
                        if let Some(mid) = job.media_id.clone() {
                            if let Some(media) = self.data.library.iter_mut().find(|m| m.id == mid)
                            {
                                media.progress = progress;
                                media.downloaded_bytes = downloaded_bytes;
                                if let Some(total) = total_bytes {
                                    media.total_bytes = Some(total);
                                }
                                media.speed_bps = Some(speed_bps);
                                media.status = MediaStatus::Downloading;
                            }
                        }
                    }
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {
                    self.data_dirty = true;
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Empty)
                | Err(tokio::sync::broadcast::error::TryRecvError::Closed) => break,
            }
        }
    }

    fn process_tasks(&mut self) {
        while let Ok(task) = self.task_rx.try_recv() {
            match task {
                AppTask::Inspected(result) => {
                    self.import.inspecting = false;
                    match result {
                        Ok(preview) => {
                            if self.import.options.source_dir.is_none() {
                                self.import.options.source_dir =
                                    preview.source_dir.as_ref().map(PathBuf::from);
                            }
                            self.import.options.queue_sync = false;
                            self.import.preview = Some(preview);
                            self.import.preview_error = None;
                        }
                        Err(err) => {
                            self.import.preview = None;
                            self.import.preview_error = Some(err);
                        }
                    }
                }
                AppTask::Imported(result) => {
                    self.import.importing = false;
                    match result {
                        Ok(summary) => {
                            self.toast(
                                ToastLevel::Success,
                                crate::i18n::t_seq(
                                    "Импорт завершён: подписок +{}, видео +{}",
                                    &[
                                        &summary.subscriptions_added.to_string(),
                                        &summary.media_added.to_string(),
                                    ],
                                ),
                            );
                            self.import.result = Some(summary);
                            self.import.result_error = None;
                            self.data_dirty = true;
                            self.settings_ui.tool_refresh_at =
                                Instant::now() - Duration::from_secs(10);
                        }
                        Err(err) => {
                            self.import.result_error = Some(err.clone());
                            self.toast(
                                ToastLevel::Error,
                                format!(
                                    "{}: {}",
                                    i18n::t("Ошибка импорта"),
                                    truncate_text(&err, 180)
                                ),
                            );
                        }
                    }
                }
                AppTask::Notice(result) => match result {
                    Ok(message) => {
                        if !message.is_empty() {
                            self.toast(ToastLevel::Success, message);
                        }
                        self.data_dirty = true;
                    }
                    Err(err) => self.toast(ToastLevel::Error, err),
                },
                AppTask::YtdlpInstalled(result) => {
                    self.settings_ui.installing_ytdlp = false;
                    match result {
                        Ok(message) => {
                            self.toast(ToastLevel::Success, message);
                            self.refresh_tool_versions();
                        }
                        Err(err) => self.toast(
                            ToastLevel::Error,
                            format!("yt-dlp: {}", truncate_text(&err, 180)),
                        ),
                    }
                }
                AppTask::FfmpegInstalled(result) => {
                    self.settings_ui.installing_ffmpeg = false;
                    match result {
                        Ok(message) => {
                            self.toast(ToastLevel::Success, message);
                            self.refresh_tool_versions();
                            self.data_dirty = true;
                        }
                        Err(err) => self.toast(
                            ToastLevel::Error,
                            format!("FFmpeg: {}", truncate_text(&err, 180)),
                        ),
                    }
                }
                AppTask::AccountLogin(result) => {
                    self.account_ui.login_in_progress = false;
                    self.account_ui.login_cancel = None;
                    match result {
                        Ok(account) => {
                            self.account_ui.username_input = account.username.clone();
                            self.account_ui.last_error = None;
                            self.account_ui.check_result = Some(true);
                        }
                        Err(err) => {
                            if err.contains("отменён") {
                                self.toast(ToastLevel::Info, i18n::backend_text(&err));
                            } else {
                                self.account_ui.last_error = Some(i18n::backend_text(&err));
                            }
                        }
                    }
                    self.data_dirty = true;
                }
                AppTask::AccountChecked(result) => {
                    self.account_ui.checking = false;
                    match result {
                        Ok(alive) => {
                            self.account_ui.check_result = Some(alive);
                            self.toast(
                                if alive {
                                    ToastLevel::Success
                                } else {
                                    ToastLevel::Warning
                                },
                                if alive {
                                    crate::i18n::t("Сессия TikTok активна").to_string()
                                } else {
                                    crate::i18n::t(
                                        "Сессия TikTok истекла. Войдите в аккаунт снова.",
                                    )
                                    .to_string()
                                },
                            );
                        }
                        Err(err) => {
                            self.toast(
                                ToastLevel::Error,
                                truncate_text(&i18n::backend_text(&err), 180),
                            );
                        }
                    }
                    self.data_dirty = true;
                }
            }
        }
    }

    pub fn refresh_data(&mut self) {
        let query = self.current_media_query();
        let include_finished = self.queue_show_finished;
        let result: anyhow::Result<AppData> = (|| {
            let conn = self.engine.pool.get()?;
            let stats = self.engine.dashboard()?;
            let queue_stats = tokload_core::store::queue_stats(&conn)?;
            let subscriptions = tokload_core::store::list_subscriptions(&conn, None, true)?;
            let library = tokload_core::store::list_media(&conn, &query)?;
            let jobs = tokload_core::store::list_jobs(&conn, include_finished, 250)?;
            let history = tokload_core::store::list_import_history(&conn, 8)?;
            Ok(AppData {
                stats,
                queue_stats,
                subscriptions,
                library,
                jobs,
                history,
            })
        })();
        match result {
            Ok(data) => {
                self.data = data;
                self.data_dirty = false;
                self.first_refresh_done = true;
                if let Some(open) = self.media_modal.as_ref() {
                    let id = open.id.clone();
                    if let Ok(conn) = self.engine.pool.get() {
                        if let Ok(Some(fresh)) = tokload_core::store::get_media(&conn, &id) {
                            self.media_modal = Some(fresh);
                        }
                    }
                }
            }
            Err(err) => {
                tracing::error!("refresh_data failed: {err:#}");
            }
        }
    }

    pub fn live_speed(&self) -> i64 {
        self.data
            .jobs
            .iter()
            .filter(|j| j.state == JobState::Running)
            .map(|j| j.speed_bps.max(0))
            .sum()
    }

    pub fn active_jobs(&self) -> usize {
        self.data
            .jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Queued | JobState::Running))
            .count()
    }

    pub fn has_running_jobs(&self) -> bool {
        self.data.jobs.iter().any(|j| j.state == JobState::Running)
            || self.data.queue_stats.queued > 0
    }

    pub fn current_media_query(&self) -> MediaQuery {
        match self.page {
            Page::Dashboard => MediaQuery {
                sort: MediaSort::DefaultOrder,
                limit: 12,
                ..Default::default()
            },
            Page::Subscriptions => {
                if let Some(id) = &self.subs_ui.detail_id {
                    let mut q = MediaQuery {
                        subscription_id: Some(id.clone()),
                        search: self.subs_ui.detail_search.clone(),
                        sort: MediaSort::Newest,
                        limit: 500,
                        ..Default::default()
                    };
                    match self.subs_ui.detail_filter {
                        DetailFilter::All => {}
                        DetailFilter::Done => q.status = Some(MediaStatus::Done),
                        DetailFilter::Pending => {
                            // Pending includes freshly discovered items waiting for their batch.
                            q.status = Some(MediaStatus::Pending);
                        }
                        DetailFilter::Failed => q.status = Some(MediaStatus::Failed),
                        DetailFilter::Photos => q.kind = Some("photo".into()),
                        DetailFilter::Favorites => q.favorites_only = true,
                    }
                    q
                } else if self.detail_filter_is_active() {
                    // Not used on the list page, but keeps refresh deterministic.
                    MediaQuery {
                        limit: 0,
                        ..Default::default()
                    }
                } else {
                    MediaQuery {
                        limit: 0,
                        ..Default::default()
                    }
                }
            }
            Page::Library => {
                let mut q = MediaQuery {
                    search: self.library_ui.search.clone(),
                    sort: self.library_ui.sort.sort(),
                    limit: 400,
                    ..Default::default()
                };
                match self.library_ui.filter {
                    LibFilter::All => {}
                    LibFilter::Done => q.status = Some(MediaStatus::Done),
                    LibFilter::Active => q.status = Some(MediaStatus::Queued),
                    LibFilter::Failed => q.status = Some(MediaStatus::Failed),
                    LibFilter::Favorites => q.favorites_only = true,
                }
                q
            }
            Page::Queue | Page::Account | Page::Import | Page::Settings => MediaQuery {
                sort: MediaSort::RecentlyDownloaded,
                limit: 12,
                ..Default::default()
            },
        }
    }

    fn detail_filter_is_active(&self) -> bool {
        false
    }

    pub fn selected_subscription(&self) -> Option<&SubscriptionView> {
        self.subs_ui.detail_id.as_ref().and_then(|id| {
            self.data
                .subscriptions
                .iter()
                .find(|v| &v.subscription.id == id)
        })
    }

    pub fn find_media(&self, id: &str) -> Option<&MediaItem> {
        self.data.library.iter().find(|m| m.id == id)
    }

    pub fn open_media(&mut self, item: &MediaItem) {
        self.media_modal = Some(item.clone());
    }

    pub fn open_media_by_id(&mut self, id: &str) {
        let found = self
            .engine
            .pool
            .get()
            .ok()
            .and_then(|conn| tokload_core::store::get_media(&conn, id).ok().flatten());
        if let Some(item) = found {
            self.media_modal = Some(item);
        }
    }

    // -----------------------------------------------------------------------
    // Shared actions
    // -----------------------------------------------------------------------

    pub fn quick_add(&mut self, input: &str, uninterrupted: bool, pinned: bool) {
        let trimmed = input.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        match self.engine.add_subscription_from_input(&trimmed, |new| {
            new.download_without_interruptions = uninterrupted;
            new.pinned = pinned;
        }) {
            Ok((sub, true)) => {
                self.toast(
                    ToastLevel::Success,
                    crate::i18n::t_seq("Подписка {} добавлена — начинаю загрузку", &[&sub.title]),
                );
                self.navigate(Page::Subscriptions);
                self.subs_ui.detail_id = Some(sub.id);
                self.subs_ui.detail_filter = DetailFilter::All;
                self.data_dirty = true;
            }
            Ok((sub, false)) => {
                self.toast(
                    ToastLevel::Info,
                    crate::i18n::t_seq("{} уже есть в подписках", &[&sub.title]),
                );
                self.navigate(Page::Subscriptions);
                self.subs_ui.detail_id = Some(sub.id);
                self.data_dirty = true;
            }
            Err(err) => {
                self.toast(ToastLevel::Error, format!("{err:#}"));
            }
        }
    }

    pub fn sync_all(&mut self, pinned_only: bool) {
        match self.engine.sync_all(pinned_only, 100) {
            Ok(0) => self.toast(
                ToastLevel::Info,
                if pinned_only {
                    crate::i18n::t("Нет закреплённых подписок для обновления")
                } else {
                    crate::i18n::t("Нет подписок для обновления")
                },
            ),
            Ok(n) => self.toast(
                ToastLevel::Info,
                crate::i18n::t_seq("Обновляю {}…", &[&i18n::plural(n as i64, "subscription")]),
            ),
            Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
        }
        self.data_dirty = true;
    }

    pub fn toggle_queue_pause(&mut self) {
        let paused = !self.engine.queue_paused();
        self.engine.pause_queue(paused);
        self.toast(
            ToastLevel::Info,
            if paused {
                crate::i18n::t("Очередь приостановлена")
            } else {
                crate::i18n::t("Очередь продолжает работу")
            },
        );
        self.data_dirty = true;
    }

    pub fn choose_import_file(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title(crate::i18n::t("Выберите базу или экспорт 4K Tokkit"))
            .add_filter(
                "4K Tokkit / TikLoad",
                &["sqlite", "sqlite3", "db", "json", "csv", "backup", "bak"],
            )
            .add_filter(crate::i18n::t("Все файлы"), &["*"])
            .pick_file();
        if let Some(path) = picked {
            self.set_import_path(path);
        }
    }

    pub fn set_import_path(&mut self, path: PathBuf) {
        self.import = ImportUiState {
            path: Some(path.clone()),
            inspecting: true,
            ..Default::default()
        };
        self.spawn_task(async move {
            let result = Engine::inspect_file(path)
                .await
                .map_err(|e| format!("{e:#}"));
            AppTask::Inspected(result)
        });
    }

    pub fn start_import(&mut self) {
        let Some(path) = self.import.path.clone() else {
            return;
        };
        if self.import.preview.is_none() || self.import.importing {
            return;
        }
        self.import.importing = true;
        self.import.result_error = None;
        let options = self.import.options.clone();
        let engine = self.engine.clone();
        self.spawn_task(async move {
            let result = engine
                .import_file(path, options)
                .await
                .map_err(|e| format!("{e:#}"));
            AppTask::Imported(result)
        });
    }

    pub fn save_settings(&mut self) {
        let mut draft = self.settings_ui.draft.clone();
        draft.theme = self.engine.settings().theme;
        match self.engine.update_settings(draft, true) {
            Ok(saved) => {
                self.settings_ui.draft = saved;
                self.settings_ui.dirty = false;
                self.toast(ToastLevel::Success, crate::i18n::t("Настройки сохранены"));
                self.data_dirty = true;
                self.thumbs.set_http(self.engine.http());
            }
            Err(err) => self.toast(
                ToastLevel::Error,
                format!(
                    "{}: {err:#}",
                    crate::i18n::t("Не удалось сохранить настройки")
                ),
            ),
        }
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        let mut current = self.engine.settings();
        if current.theme == mode {
            return;
        }
        current.theme = mode;
        match self.engine.update_settings(current, true) {
            Ok(saved) => {
                if !self.settings_ui.dirty {
                    self.settings_ui.draft.theme = saved.theme;
                }
                self.applied_theme = None;
                self.ctx.request_repaint();
            }
            Err(err) => self.toast(
                ToastLevel::Error,
                format!("{}: {err:#}", crate::i18n::t("Не удалось сменить тему")),
            ),
        }
    }

    pub fn export_action(&mut self, kind: ExportKind) {
        let dialog = rfd::FileDialog::new().set_title(crate::i18n::t("Сохранить файл"));
        let picked = match kind {
            ExportKind::SubscriptionsJson => dialog
                .set_file_name("tikload-subscriptions.json")
                .add_filter("JSON", &["json"])
                .save_file(),
            ExportKind::SubscriptionsCsv => dialog
                .set_file_name("tikload-subscriptions.csv")
                .add_filter("CSV", &["csv"])
                .save_file(),
            ExportKind::LibraryCsv => dialog
                .set_file_name("tikload-library.csv")
                .add_filter("CSV", &["csv"])
                .save_file(),
            ExportKind::Backup => dialog
                .set_file_name("tikload-backup.sqlite")
                .add_filter("SQLite", &["sqlite"])
                .save_file(),
        };
        let Some(path) = picked else { return };
        let engine = self.engine.clone();
        let label = kind.label();
        self.spawn_task(async move {
            let joined = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                let conn = engine.pool.get()?;
                let summary = match kind {
                    ExportKind::SubscriptionsJson => {
                        tokload_core::import::export_subscriptions_json(&conn, &path)?
                    }
                    ExportKind::SubscriptionsCsv => {
                        tokload_core::import::export_subscriptions_csv(&conn, &path)?
                    }
                    ExportKind::LibraryCsv => {
                        tokload_core::import::export_library_csv(&conn, &path, None)?
                    }
                    ExportKind::Backup => tokload_core::import::export_backup(&conn, &path)?,
                };
                Ok(format!(
                    "{}: {}, {} → {}",
                    label,
                    i18n::plural(summary.subscriptions, "subscription"),
                    i18n::plural(summary.media, "video"),
                    summary.path
                ))
            })
            .await;
            let result = match joined {
                Ok(inner) => inner,
                Err(err) => Err(anyhow::anyhow!("export task failed: {err}")),
            };
            match result {
                Ok(message) => AppTask::Notice(Ok(message)),
                Err(err) => AppTask::Notice(Err(format!("{err:#}"))),
            }
        });
    }

    pub fn set_language(&mut self, lang: Language) {
        let mut current = self.engine.settings();
        if current.language == lang {
            return;
        }
        current.language = lang;
        match self.engine.update_settings(current, true) {
            Ok(saved) => {
                self.settings_ui.draft.language = saved.language;
                i18n::set_language(lang);
                self.data_dirty = true;
                self.ctx.request_repaint();
            }
            Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
        }
    }

    /// Download/update the managed yt-dlp binary in the background.
    pub fn install_ytdlp_tool(&mut self) {
        if self.settings_ui.installing_ytdlp {
            return;
        }
        self.settings_ui.installing_ytdlp = true;
        let engine = self.engine.clone();
        self.spawn_task(async move {
            let result = tokload_core::extract::ytdlp::install_ytdlp(&engine.paths, &engine.http())
                .await
                .map(|path| i18n::t_seq("yt-dlp установлен: {}", &[&path.display().to_string()]))
                .map_err(|e| format!("{e:#}"));
            AppTask::YtdlpInstalled(result)
        });
    }

    /// Download/update the managed FFmpeg binary in the background.
    pub fn install_ffmpeg_tool(&mut self) {
        if self.settings_ui.installing_ffmpeg {
            return;
        }
        self.settings_ui.installing_ffmpeg = true;
        let engine = self.engine.clone();
        self.spawn_task(async move {
            let result =
                tokload_core::extract::ytdlp::install_ffmpeg(&engine.paths, &engine.http())
                    .await
                    .map(|path| {
                        i18n::t_seq("FFmpeg установлен: {}", &[&path.display().to_string()])
                    })
                    .map_err(|e| format!("{e:#}"));
            AppTask::FfmpegInstalled(result)
        });
    }

    /// One-click setup: install whichever managed tools are currently missing.
    pub fn install_missing_tools(&mut self) {
        self.refresh_tool_versions();
        if self.settings_ui.ytdlp_version.is_none() {
            self.install_ytdlp_tool();
        }
        if self.settings_ui.ffmpeg_version.is_none() {
            self.install_ffmpeg_tool();
        }
    }

    pub fn start_account_login(&mut self) {
        if self.account_ui.login_in_progress {
            return;
        }
        let username = self
            .account_ui
            .username_input
            .trim()
            .trim_start_matches('@')
            .trim()
            .to_string();
        if username.is_empty() {
            self.account_ui.last_error =
                Some(i18n::t("Укажите имя аккаунта TikTok (например, @username).").to_string());
            return;
        }
        self.account_ui.last_error = None;
        let cancel = CancellationToken::new();
        self.account_ui.login_cancel = Some(cancel.clone());
        self.account_ui.login_in_progress = true;
        let engine = self.engine.clone();
        self.spawn_task(async move {
            let result = engine
                .login_tiktok(&username, cancel)
                .await
                .map_err(|e| format!("{e:#}"));
            AppTask::AccountLogin(result)
        });
    }

    pub fn cancel_account_login(&mut self) {
        if let Some(cancel) = self.account_ui.login_cancel.take() {
            cancel.cancel();
        }
        self.account_ui.login_in_progress = false;
    }

    pub fn start_account_check(&mut self) {
        if self.account_ui.checking {
            return;
        }
        self.account_ui.checking = true;
        let engine = self.engine.clone();
        self.spawn_task(async move {
            let result = engine
                .check_tiktok_session()
                .await
                .map_err(|e| format!("{e:#}"));
            AppTask::AccountChecked(result)
        });
    }

    pub fn download_account_collection(&mut self, kind: SubscriptionKind) {
        match self.engine.add_account_collection(kind) {
            Ok((sub, added)) => {
                self.toast(
                    ToastLevel::Info,
                    if added {
                        i18n::t("Коллекция добавлена — начинаю загрузку").to_string()
                    } else {
                        format!("{} — {}", i18n::t("Обновляю коллекцию"), sub.title)
                    },
                );
                self.navigate(Page::Subscriptions);
                self.subs_ui.detail_id = Some(sub.id);
                self.subs_ui.detail_filter = DetailFilter::All;
                self.subs_ui.detail_search.clear();
                self.data_dirty = true;
            }
            Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
        }
    }

    pub fn execute_confirm(&mut self, confirm: ConfirmState) {
        match confirm.action {
            ConfirmAction::DeleteSubscription(id) => {
                let delete_files = confirm.delete_files;
                match self.engine.delete_subscription(&id, delete_files) {
                    Ok(true) => {
                        self.toast(
                            ToastLevel::Success,
                            if delete_files {
                                crate::i18n::t("Подписка и её файлы удалены")
                            } else {
                                crate::i18n::t("Подписка удалена, файлы остались на диске")
                            },
                        );
                        if self.subs_ui.detail_id.as_deref() == Some(id.as_str()) {
                            self.subs_ui.detail_id = None;
                        }
                    }
                    Ok(false) => {}
                    Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                }
            }
            ConfirmAction::DeleteMedia(id) => {
                let delete_files = confirm.delete_files;
                if self
                    .media_modal
                    .as_ref()
                    .map(|m| m.id == id)
                    .unwrap_or(false)
                {
                    self.media_modal = None;
                }
                match self.engine.delete_media(&[id], delete_files) {
                    Ok(_) => self.toast(
                        ToastLevel::Success,
                        if delete_files {
                            crate::i18n::t("Видео и файл удалены")
                        } else {
                            crate::i18n::t("Видео удалено из библиотеки, файл остался")
                        },
                    ),
                    Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
                }
            }
            ConfirmAction::LogoutAccount => {
                self.engine.logout_tiktok();
                self.account_ui.check_result = None;
                self.account_ui.last_error = None;
                self.account_ui.login_in_progress = false;
                self.account_ui.login_cancel = None;
            }
            ConfirmAction::ClearFinished => match self.engine.clear_finished_jobs() {
                Ok(n) => {
                    self.toast(
                        ToastLevel::Info,
                        crate::i18n::t_seq(
                            "История очереди очищена: {}",
                            &[&i18n::plural(n as i64, "entry")],
                        ),
                    );
                    self.queue_show_finished = false;
                }
                Err(err) => self.toast(ToastLevel::Error, format!("{err:#}")),
            },
        }
        self.data_dirty = true;
    }

    // -----------------------------------------------------------------------
    // Root UI
    // -----------------------------------------------------------------------

    pub fn root_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        i18n::set_language(self.engine.settings().language);
        self.drain_events();
        self.process_tasks();
        self.thumbs.poll(&ctx);

        let settings = self.engine.settings();
        if self.applied_theme != Some(settings.theme) {
            apply_theme(&ctx, settings.theme);
            self.applied_theme = Some(settings.theme);
            ui.ctx().request_repaint();
        }
        if !self.settings_ui.dirty && self.settings_ui.draft.theme != settings.theme {
            self.settings_ui.draft.theme = settings.theme;
        }
        if !self.settings_ui.dirty && self.settings_ui.draft != settings {
            // External settings changes (import, other window) are picked up when clean.
            self.settings_ui.draft = settings.clone();
        }
        if self.first_refresh_done
            && self.settings_ui.tool_refresh_at.elapsed() > Duration::from_secs(4)
        {
            self.refresh_tool_versions();
        }
        if self.data_dirty {
            self.refresh_data();
        }

        // Accept a database/export dropped anywhere on the window as an import.
        if let Some(path) =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            if path.is_file() {
                self.navigate(Page::Import);
                self.set_import_path(path);
                self.toast(
                    ToastLevel::Info,
                    crate::i18n::t("Файл передан на анализ — проверьте схему перед импортом"),
                );
            }
        }

        let p = Palette::of(settings.theme);
        let root_rect = ui.max_rect();
        ui.painter()
            .rect_filled(root_rect, CornerRadius::ZERO, p.bg);

        // Escape closes the topmost overlay.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.add_dialog.open {
                self.add_dialog.open = false;
            } else if self.confirm.is_some() {
                self.confirm = None;
            } else if self.media_modal.is_some() {
                self.media_modal = None;
            }
        }

        let rtl = i18n::is_rtl();
        let sidebar_frame = Frame::NONE.fill(p.sidebar).inner_margin(Margin {
            left: 16,
            right: 16,
            top: 22,
            bottom: 16,
        });
        if rtl {
            egui::Panel::right("tikload-sidebar")
                .exact_size(236.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(sidebar_frame)
                .show(ui, |ui| {
                    self.sidebar_ui(ui, &p);
                });
        } else {
            egui::Panel::left("tikload-sidebar")
                .exact_size(236.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(sidebar_frame)
                .show(ui, |ui| {
                    self.sidebar_ui(ui, &p);
                });
        }
        let content_frame = Frame::NONE.fill(p.bg);
        let mut draw_central = |ui: &mut Ui| {
            let full = ui.max_rect();
            let x = if rtl {
                full.right() - 0.5
            } else {
                full.left() + 0.5
            };
            ui.painter().line_segment(
                [pos2(x, full.top()), pos2(x, full.bottom())],
                Stroke::new(1.0, p.border),
            );
            match self.page {
                Page::Dashboard => self.page_dashboard(ui, &p),
                Page::Subscriptions => self.page_subscriptions(ui, &p),
                Page::Library => self.page_library(ui, &p),
                Page::Queue => self.page_queue(ui, &p),
                Page::Account => self.page_account(ui, &p),
                Page::Import => self.page_import(ui, &p),
                Page::Settings => self.page_settings(ui, &p),
            }
        };
        egui::CentralPanel::default()
            .frame(content_frame)
            .show(ui, |ui| draw_central(ui));

        self.show_add_dialog(&ctx, &p);
        self.show_media_modal(&ctx, &p);
        self.show_confirm(&ctx, &p);
        self.show_toast(&ctx, &p);

        // Toast + drag-and-drop overlay bookkeeping.
        if let Some(toast) = &self.toast {
            let elapsed = toast.created.elapsed();
            if elapsed > Duration::from_secs(5) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        if self.has_running_jobs()
            || self.import.inspecting
            || self.import.importing
            || self.settings_ui.installing_ytdlp
            || self.settings_ui.installing_ffmpeg
            || self.account_ui.checking
        {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        self.last_tick = Instant::now();
        if let Some(mut harness) = self.dev.take() {
            crate::dev::tick(self, &ctx, &mut harness, self.started);
            self.dev = Some(harness);
        }
    }

    fn sidebar_ui(&mut self, ui: &mut Ui, p: &Palette) {
        let rtl = i18n::is_rtl();
        // Brand lockup.
        if rtl {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (logo_rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                    ui.painter()
                        .rect_filled(logo_rect, CornerRadius::same(11), p.accent);
                    ui.painter().text(
                        logo_rect.center(),
                        Align2::CENTER_CENTER,
                        ic::DOWNLOAD_SIMPLE,
                        icon_font(20.0),
                        p.white,
                    );
                    ui.label(rich("TikLoad", 21.0, Weight::DisplayBold, p.text));
                },
            );
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (logo_rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                ui.painter()
                    .rect_filled(logo_rect, CornerRadius::same(11), p.accent);
                ui.painter().text(
                    logo_rect.center(),
                    Align2::CENTER_CENTER,
                    ic::DOWNLOAD_SIMPLE,
                    icon_font(20.0),
                    p.white,
                );
                ui.label(rich("TikLoad", 21.0, Weight::DisplayBold, p.text));
            });
        }
        ui.add_space(26.0);
        ui.label(rich(i18n::t("БИБЛИОТЕКА"), 10.3, Weight::SemiBold, p.text3));
        ui.add_space(6.0);

        let active_jobs = self.active_jobs();
        let items: [(Page, &str, &str, Option<String>); 5] = [
            (Page::Dashboard, ic::HOUSE, i18n::t("Обзор"), None),
            (
                Page::Subscriptions,
                ic::USER_SQUARE,
                i18n::t("Подписки"),
                if self.data.stats.subscriptions > 0 {
                    Some(format_count(self.data.stats.subscriptions))
                } else {
                    None
                },
            ),
            (
                Page::Library,
                ic::FILM_STRIP,
                i18n::t("Библиотека"),
                if self.data.stats.media_done > 0 {
                    Some(format_count(self.data.stats.media_done))
                } else {
                    None
                },
            ),
            (
                Page::Queue,
                ic::LIST_CHECKS,
                i18n::t("Очередь"),
                if active_jobs > 0 {
                    Some(active_jobs.to_string())
                } else {
                    None
                },
            ),
            (Page::Account, ic::USER_CIRCLE, i18n::t("Аккаунт"), None),
        ];
        for (page, icon, label, badge_text) in items {
            if self.nav_row(ui, p, icon, label, badge_text.as_deref(), self.page == page) {
                self.navigate(page);
            }
            ui.add_space(2.0);
        }
        ui.add_space(16.0);
        ui.label(rich(i18n::t("ДАННЫЕ"), 10.5, Weight::SemiBold, p.text3));
        ui.add_space(6.0);
        let items2: [(Page, &str, &str, Option<String>); 2] = [
            (
                Page::Import,
                ic::DATABASE,
                i18n::t("Импорт"),
                self.import.preview.as_ref().map(|_| "4K".to_string()),
            ),
            (Page::Settings, ic::GEAR_SIX, i18n::t("Настройки"), None),
        ];
        for (page, icon, label, badge_text) in items2 {
            if self.nav_row(ui, p, icon, label, badge_text.as_deref(), self.page == page) {
                self.navigate(page);
            }
            ui.add_space(2.0);
        }

        // Push the status card to the bottom.
        let bottom_reserve = 138.0;
        let remaining = (ui.available_height() - bottom_reserve).max(0.0);
        ui.add_space(remaining);

        // Queue status mini-card (compact: no empty progress track or filler text).
        let paused = self.engine.queue_paused();
        let active = self.data.queue_stats.running;
        let queued = self.data.queue_stats.queued;
        let speed = self.live_speed();
        let (title, subtitle, color, icon) = if paused {
            (
                i18n::t("Пауза"),
                if queued > 0 {
                    i18n::plural(queued, "job")
                } else {
                    String::new()
                },
                p.warning,
                ic::PAUSE,
            )
        } else if active > 0 || queued > 0 {
            (
                i18n::t("Идёт загрузка"),
                format!(
                    "{} · {}",
                    i18n::plural(active.max(1), "stream"),
                    format_speed(speed)
                ),
                p.accent,
                ic::ARROWS_CLOCKWISE,
            )
        } else {
            (
                i18n::t("Всё сохранено"),
                String::new(),
                p.teal,
                ic::CHECK_CIRCLE,
            )
        };
        let has_bar = !paused && (active > 0 || queued > 0);
        let card_h = if has_bar { 72.0 } else { 56.0 };
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), card_h), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if ui.is_rect_visible(rect) {
            let bg = if resp.hovered() { p.hover } else { p.surface };
            ui.painter().rect_filled(rect, CornerRadius::same(13), bg);
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                CornerRadius::same(13),
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
            let tile = if rtl {
                Rect::from_min_size(
                    pos2(
                        rect.right() - 12.0 - 30.0,
                        rect.center().y - if has_bar { 17.0 } else { 15.0 },
                    ),
                    vec2(30.0, 30.0),
                )
            } else {
                Rect::from_min_size(
                    pos2(
                        rect.left() + 12.0,
                        rect.center().y - if has_bar { 17.0 } else { 15.0 },
                    ),
                    vec2(30.0, 30.0),
                )
            };
            icon_tile(
                ui,
                tile,
                icon,
                color,
                with_alpha(color, if p.dark { 34 } else { 24 }),
                16.0,
            );
            let base_y = rect.center().y
                - if has_bar {
                    11.0
                } else {
                    if subtitle.is_empty() { 0.0 } else { 8.0 }
                };
            let (anchor, text_x) = if rtl {
                (Align2::RIGHT_CENTER, tile.left() - 10.0)
            } else {
                (Align2::LEFT_CENTER, tile.right() + 10.0)
            };
            ui.painter().text(
                pos2(text_x, base_y),
                anchor,
                title,
                font(12.5, Weight::SemiBold),
                p.text,
            );
            if !subtitle.is_empty() {
                ui.painter().text(
                    pos2(text_x, base_y + 16.0),
                    anchor,
                    truncate_text(&subtitle, 26),
                    font(11.0, Weight::Regular),
                    p.text2,
                );
            }
            if has_bar {
                let track = Rect::from_min_max(
                    pos2(rect.left() + 12.0, rect.bottom() - 13.0),
                    pos2(rect.right() - 12.0, rect.bottom() - 7.0),
                );
                paint_progress(
                    ui.painter(),
                    track,
                    p,
                    if active > 0 { None } else { Some(0.0) },
                    6.0,
                    p.accent,
                    ui.input(|i| i.time),
                );
            }
        }
        if resp.clicked() {
            self.navigate(Page::Queue);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if rtl {
                let next = if p.dark {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                let tip = if p.dark {
                    i18n::t("Светлая тема")
                } else {
                    i18n::t("Тёмная тема")
                };
                if icon_btn(
                    ui,
                    p,
                    if p.dark { ic::SUN } else { ic::MOON },
                    26.0,
                    BtnKind::Ghost,
                    tip,
                    true,
                )
                .clicked()
                {
                    self.set_theme(next);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rich("TikLoad 0.1.0", 11.0, Weight::Medium, p.text3));
                });
            } else {
                ui.label(rich("TikLoad 0.1.0", 11.0, Weight::Medium, p.text3));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let next = if p.dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    let tip = if p.dark {
                        i18n::t("Светлая тема")
                    } else {
                        i18n::t("Тёмная тема")
                    };
                    if icon_btn(
                        ui,
                        p,
                        if p.dark { ic::SUN } else { ic::MOON },
                        26.0,
                        BtnKind::Ghost,
                        tip,
                        true,
                    )
                    .clicked()
                    {
                        self.set_theme(next);
                    }
                });
            }
        });
    }

    fn nav_row(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        icon: &str,
        label: &str,
        badge_text: Option<&str>,
        active: bool,
    ) -> bool {
        let rtl = i18n::is_rtl();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if ui.is_rect_visible(rect) {
            let bg = if active {
                p.accent_soft
            } else if resp.hovered() {
                p.hover
            } else {
                Color32::TRANSPARENT
            };
            if bg.a() > 0 {
                ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
            }
            let fg = if active {
                p.accent
            } else if resp.hovered() {
                p.text
            } else {
                p.text2
            };
            let weight = if active {
                Weight::SemiBold
            } else {
                Weight::Medium
            };
            if rtl {
                ui.painter().text(
                    pos2(rect.right() - 16.0, rect.center().y + 0.2),
                    Align2::CENTER_CENTER,
                    icon,
                    icon_font(18.0),
                    fg,
                );
                ui.painter().text(
                    pos2(rect.right() - 42.0, rect.center().y - 0.2),
                    Align2::RIGHT_CENTER,
                    label,
                    font(14.0, weight),
                    fg,
                );
            } else {
                ui.painter().text(
                    pos2(rect.left() + 16.0, rect.center().y + 0.2),
                    Align2::CENTER_CENTER,
                    icon,
                    icon_font(18.0),
                    fg,
                );
                ui.painter().text(
                    pos2(rect.left() + 42.0, rect.center().y - 0.2),
                    Align2::LEFT_CENTER,
                    label,
                    font(14.0, weight),
                    fg,
                );
            }
            if let Some(text) = badge_text {
                let fnt = font(10.8, Weight::SemiBold);
                let tw = ui
                    .painter()
                    .layout_no_wrap(text.to_string(), fnt.clone(), fg)
                    .size()
                    .x;
                let bw = tw + 14.0;
                let bx = if rtl {
                    rect.left() + 8.0
                } else {
                    rect.right() - bw - 8.0
                };
                let b = Rect::from_min_size(pos2(bx, rect.center().y - 10.0), vec2(bw, 20.0));
                let badge_bg = if active {
                    with_alpha(p.accent, 26)
                } else {
                    p.surface2
                };
                ui.painter()
                    .rect_filled(b, CornerRadius::same(10), badge_bg);
                ui.painter().text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    text,
                    fnt,
                    if active { p.accent } else { p.text2 },
                );
            }
        }
        resp.clicked()
    }

    // -----------------------------------------------------------------------
    // Overlays (implemented in modals.rs)
    // -----------------------------------------------------------------------

    fn show_add_dialog(&mut self, ctx: &Context, p: &Palette) {
        crate::modals::add_dialog(self, ctx, p);
    }
    fn show_media_modal(&mut self, ctx: &Context, p: &Palette) {
        crate::modals::media_modal(self, ctx, p);
    }
    fn show_confirm(&mut self, ctx: &Context, p: &Palette) {
        crate::modals::confirm_dialog(self, ctx, p);
    }

    fn show_toast(&mut self, ctx: &Context, p: &Palette) {
        let Some(toast) = &self.toast else { return };
        let elapsed = toast.created.elapsed().as_secs_f32();
        let fade = if elapsed < 0.18 {
            elapsed / 0.18
        } else if elapsed > 4.6 {
            ((5.0 - elapsed) / 0.4).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let (icon, color, bg, fg) = match toast.level {
            ToastLevel::Info => (
                ic::INFO,
                p.teal,
                if p.dark { p.surface3 } else { p.text },
                if p.dark { p.text } else { p.white },
            ),
            ToastLevel::Success => (
                ic::CHECK_CIRCLE,
                p.success,
                if p.dark { p.surface3 } else { p.text },
                if p.dark { p.text } else { p.white },
            ),
            ToastLevel::Warning => (
                ic::WARNING,
                p.warning,
                if p.dark { p.surface3 } else { p.text },
                if p.dark { p.text } else { p.white },
            ),
            ToastLevel::Error => (
                ic::X_CIRCLE,
                p.danger,
                if p.dark { p.surface3 } else { p.text },
                if p.dark { p.text } else { p.white },
            ),
        };
        let mut closed = false;
        egui::Area::new(Id::new("tikload-toast"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-22.0, -20.0))
            .order(Order::Tooltip)
            .interactable(true)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(bg)
                    .corner_radius(CornerRadius::same(13))
                    .inner_margin(Margin {
                        left: 14,
                        right: 10,
                        top: 11,
                        bottom: 11,
                    })
                    .shadow(p.modal_shadow())
                    .show(ui, |ui| {
                        ui.set_max_width(400.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            ui.label(icon_rich(icon, 17.0, color));
                            ui.add(
                                egui::Label::new(rich(&toast.message, 13.0, Weight::Medium, fg))
                                    .wrap(),
                            );
                            let _ = fade;
                            let x = Btn::new("")
                                .icon(ic::X)
                                .kind(BtnKind::Ghost)
                                .height(24.0)
                                .width(24.0)
                                .font_size(12.0)
                                .show(
                                    ui,
                                    &Palette::of(if p.dark {
                                        ThemeMode::Dark
                                    } else {
                                        ThemeMode::Light
                                    }),
                                );
                            if x.clicked() {
                                closed = true;
                            }
                        });
                    });
            });
        if closed {
            self.toast = None;
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ExportKind {
    SubscriptionsJson,
    SubscriptionsCsv,
    LibraryCsv,
    Backup,
}

impl ExportKind {
    fn label(self) -> &'static str {
        match self {
            Self::SubscriptionsJson => crate::i18n::t("Экспорт подписок JSON"),
            Self::SubscriptionsCsv => crate::i18n::t("Экспорт подписок CSV"),
            Self::LibraryCsv => crate::i18n::t("Экспорт библиотеки CSV"),
            Self::Backup => crate::i18n::t("Резервная копия"),
        }
    }
}

/// Shared scroll container with comfortable page margins.
pub fn scroll_page<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(24.0);
            let inner = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(30.0);
                ui.vertical(|ui| {
                    // Reset the horizontal spacing zeroed for the left page
                    // margin above; otherwise buttons and chips inside pages
                    // inherit zero spacing and visually stick together.
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let width = (ui.available_width() - 30.0).max(320.0);
                    ui.set_width(width);
                    add(ui)
                })
            });
            ui.add_space(28.0);
            inner.inner.inner
        })
        .inner
}

/// Standard page heading: big display title, muted subtitle and right-aligned actions.
pub fn page_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(rich(title, 28.5, Weight::DisplayBold, p.text));
            ui.add_space(1.0);
            ui.label(rich(subtitle, 13.5, Weight::Regular, p.text2));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui);
        });
    });
    ui.add_space(18.0);
}
