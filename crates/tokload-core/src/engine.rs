//! The application engine: owns storage, settings, a persistent priority queue,
//! a resizable pool of async workers, subscription synchronization, automatic
//! updates and the event stream consumed by the native UI.

use crate::account::{self, AccountSession, TikTokAccount};
use crate::db::{self, DbPool};
use crate::downloader::{self, ProgressUpdate};
use crate::extract::Extractor;
use crate::extract::ytdlp::{self, YtDlpNetwork};
use crate::models::*;
use crate::paths::AppPaths;
use crate::store::{self, SyncBookkeeping};
use crate::watermark;
use anyhow::{Context, Result, bail};
use parking_lot::RwLock;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore, broadcast, watch};
use tokio_util::sync::CancellationToken;

pub const MAX_WORKER_TASKS: usize = 16;
const JOB_LEASE_SECS: i64 = 150;
const PRIORITY_MANUAL_SYNC: i64 = 100;
const PRIORITY_MANUAL_DOWNLOAD: i64 = 90;
const PRIORITY_AUTO_SYNC: i64 = 10;

#[derive(Debug)]
struct JobFailure {
    message: String,
    retryable: bool,
}

impl JobFailure {
    fn new(message: impl Into<String>, retryable: bool) -> Self {
        Self {
            message: message.into(),
            retryable,
        }
    }
}

impl From<anyhow::Error> for JobFailure {
    fn from(value: anyhow::Error) -> Self {
        let message = format!("{value:#}");
        let retryable = !is_permanent_error(&message);
        Self { message, retryable }
    }
}

impl From<rusqlite::Error> for JobFailure {
    fn from(value: rusqlite::Error) -> Self {
        anyhow::Error::from(value).into()
    }
}

impl From<r2d2::Error> for JobFailure {
    fn from(value: r2d2::Error) -> Self {
        anyhow::Error::from(value).into()
    }
}

fn is_permanent_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    [
        "не найден",
        "не найдено",
        "не поддерживается",
        "пока не поддерживается",
        "приват",
        "закрыт",
        "удалён",
        "удален",
        "требует входа",
        "войдите",
        "скрыт",
        "сессия",
        "некоррект",
        "не установлен",
        "ffmpeg",
        "unsupported",
        "private",
        "login required",
        "not available",
        "no video",
        "не содержит видео",
        "не удалось распознать",
        "нет доступных видео",
        "доступных видео не найдено",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

pub struct Engine {
    pub paths: AppPaths,
    pub pool: DbPool,
    settings: RwLock<Settings>,
    http: RwLock<reqwest::Client>,
    events: broadcast::Sender<EngineEvent>,
    paused: AtomicBool,
    shutdown: CancellationToken,
    work_notify: Notify,
    workers_sem: watch::Sender<Arc<Semaphore>>,
    ytdlp_lock: tokio::sync::Mutex<()>,
    background_started: AtomicBool,
    account: RwLock<Option<TikTokAccount>>,
}

impl Engine {
    /// Open the data directory, run migrations, recover crashed jobs and start
    /// all background tasks. Must be called from inside a Tokio runtime.
    pub async fn open(paths: AppPaths) -> Result<Arc<Self>> {
        let engine = Self::open_quiet(paths).await?;
        engine.start_background();
        Ok(engine)
    }

    /// Open without spawning workers or the scheduler. Useful for tests,
    /// headless import/inspection and deterministic tooling.
    pub async fn open_quiet(paths: AppPaths) -> Result<Arc<Self>> {
        paths.ensure()?;
        let pool = db::open_pool(&paths.db_path)?;
        {
            let mut conn = pool.get().context("cannot get DB connection")?;
            db::init_schema(&mut conn)?;
        }
        let settings = {
            let conn = pool.get().context("cannot get DB connection")?;
            let existing = store::load_settings(&conn, &paths.default_output_dir)?;
            let needs_save = existing.output_dir.as_os_str().is_empty()
                || conn
                    .query_row(
                        "SELECT 1 FROM \"Settings\" WHERE \"key\" = 'app'",
                        [],
                        |_| Ok(()),
                    )
                    .is_err();
            let mut s = existing.sanitized();
            if s.output_dir.as_os_str().is_empty() {
                s.output_dir = paths.default_output_dir.clone();
            }
            if needs_save {
                store::save_settings(&conn, &s)?;
            }
            s
        };
        let _ = std::fs::create_dir_all(&settings.output_dir);
        let http = build_http_client(settings.proxy.as_deref())?;
        let (events, _) = broadcast::channel(1024);
        let workers = settings.concurrent_workers.max(1) as usize;
        let (workers_sem, _) = watch::channel(Arc::new(Semaphore::new(workers)));
        let account = account::load_account(&paths);
        let engine = Arc::new(Self {
            paths,
            pool,
            settings: RwLock::new(settings),
            http: RwLock::new(http),
            events,
            paused: AtomicBool::new(false),
            shutdown: CancellationToken::new(),
            work_notify: Notify::new(),
            workers_sem,
            ytdlp_lock: tokio::sync::Mutex::new(()),
            background_started: AtomicBool::new(false),
            account: RwLock::new(account),
        });
        // Recover jobs that were running when a previous process died.
        {
            let conn = engine.pool.get()?;
            let recovered = store::recover_running_jobs(&conn).unwrap_or(0);
            if recovered > 0 {
                tracing::info!("recovered {recovered} interrupted queue jobs");
            }
        }
        Ok(engine)
    }

    /// Spawn worker loops and the auto-update scheduler. Idempotent.
    pub fn start_background(self: &Arc<Self>) {
        if self.background_started.swap(true, Ordering::SeqCst) {
            return;
        }
        for i in 0..MAX_WORKER_TASKS {
            let engine = self.clone();
            let worker_id = format!("w-{}-{}", std::process::id(), i);
            let shutdown = self.shutdown.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = shutdown.cancelled() => {}
                    _ = engine.worker_loop(worker_id) => {}
                }
            });
        }
        let engine = self.clone();
        let shutdown = self.shutdown.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = shutdown.cancelled() => {}
                _ = engine.scheduler_loop() => {}
            }
        });
    }

    /// Stop background workers (used on graceful shutdown and in tests).
    pub fn shutdown(&self) {
        self.shutdown.cancel();
        self.work_notify.notify_waiters();
    }

    // -----------------------------------------------------------------------
    // Events, settings, HTTP
    // -----------------------------------------------------------------------

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.events.subscribe()
    }

    pub fn emit(&self, event: EngineEvent) {
        let _ = self.events.send(event);
    }

    pub fn toast(&self, level: ToastLevel, message: impl Into<String>) {
        self.emit(EngineEvent::Toast {
            level,
            message: message.into(),
        });
    }

    fn changed(&self, scope: ChangeScope) {
        self.emit(EngineEvent::Changed { scope });
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub fn http(&self) -> reqwest::Client {
        self.http.read().clone()
    }

    pub fn update_settings(&self, mut new_settings: Settings, persist: bool) -> Result<Settings> {
        new_settings = new_settings.sanitized();
        if new_settings.output_dir.as_os_str().is_empty() {
            new_settings.output_dir = self.paths.default_output_dir.clone();
        }
        if let Ok(expanded) = expand_tilde(&new_settings.output_dir) {
            new_settings.output_dir = expanded;
        }
        let old = self.settings();
        if persist {
            std::fs::create_dir_all(&new_settings.output_dir).with_context(|| {
                format!(
                    "Не удалось создать папку {}",
                    new_settings.output_dir.display()
                )
            })?;
            let conn = self.pool.get()?;
            store::save_settings(&conn, &new_settings)?;
        }
        if old.proxy != new_settings.proxy {
            let client = build_http_client(new_settings.proxy.as_deref())?;
            *self.http.write() = client;
        }
        let workers = new_settings.concurrent_workers.max(1) as usize;
        *self.settings.write() = new_settings.clone();
        let _ = self.workers_sem.send(Arc::new(Semaphore::new(workers)));
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::Settings);
        Ok(new_settings)
    }

    /// Overwrite the persisted settings directly (used by import of a TikLoad backup).
    pub fn reload_settings_from_db(&self) -> Result<Settings> {
        let loaded = {
            let conn = self.pool.get()?;
            store::load_settings(&conn, &self.paths.default_output_dir)?
        };
        self.update_settings(loaded, false)
    }

    // -----------------------------------------------------------------------
    // TikTok account session
    // -----------------------------------------------------------------------

    pub fn account(&self) -> Option<TikTokAccount> {
        self.account.read().clone()
    }

    pub fn account_logged_in(&self) -> bool {
        self.account
            .read()
            .as_ref()
            .map(|a| a.has_session_cookie())
            .unwrap_or(false)
    }

    pub fn account_session(&self) -> Option<AccountSession> {
        self.account.read().as_ref().map(|a| a.session())
    }

    pub fn account_cookie_header(&self) -> Option<String> {
        let acc = self.account.read();
        let header = acc.as_ref().map(|a| a.cookie_header()).unwrap_or_default();
        if header.trim().is_empty() {
            None
        } else {
            Some(header)
        }
    }

    /// Open the interactive browser login window and wait for the user to sign
    /// in. On success the captured cookies are verified against TikTok's
    /// account endpoint, the profile (secUid) is resolved and the session is
    /// stored in the data directory.
    pub async fn login_tiktok(
        &self,
        raw_username: &str,
        cancel: CancellationToken,
    ) -> Result<TikTokAccount> {
        let username = account::normalize_username(raw_username).ok_or_else(|| {
            anyhow::anyhow!("Укажите корректное имя аккаунта TikTok (например, @username).")
        })?;
        self.toast(ToastLevel::Info, "Открываю окно входа TikTok в браузере…");
        let cookies = account::browser_login(&self.paths, cancel).await?;
        let mut account = TikTokAccount {
            username: username.clone(),
            logged_in_at: db::now(),
            cookies,
            ..Default::default()
        };
        let settings = self.settings();
        let native = crate::extract::native::NativeClient::new(settings.proxy.as_deref())?;
        let header = account.cookie_header();

        // Enrich the session with account info when available. This tells us
        // the real signed-in handle even if the user typed a profile URL or a
        // different alias, but a blocked/unsupported info endpoint must never
        // discard valid login cookies.
        match native.fetch_account_info(&header).await {
            Ok(Some(info)) => {
                if let Some(real) = info
                    .username
                    .as_deref()
                    .and_then(account::normalize_username)
                {
                    account.username = real;
                }
                account.user_id = info.user_id;
                account.sec_uid = info.sec_uid;
                account.nickname = info.nickname;
                account.avatar_url = info.avatar_url;
            }
            Ok(None) => {
                tracing::warn!("account info returned no profile; keeping session cookies");
            }
            Err(err) => {
                tracing::warn!("account info lookup failed during login: {err:#}");
            }
        }

        // Best-effort profile metadata (secUid, avatar, nickname, user id).
        let handle = account.username.clone();
        let profile = native.resolve_profile(&handle, Some(&header)).await;
        match profile {
            Some((title, avatar, sec_uid, user_id, _bio))
                if !title
                    .as_deref()
                    .map(|t| t.starts_with("ERROR:"))
                    .unwrap_or(false)
                    && sec_uid.is_some() =>
            {
                if account.nickname.is_none() {
                    account.nickname = title;
                }
                if account.avatar_url.is_none() {
                    account.avatar_url = avatar;
                }
                if account.sec_uid.is_none() {
                    account.sec_uid = sec_uid;
                }
                if account.user_id.is_none() {
                    account.user_id = user_id;
                }
            }
            _ => {
                tracing::warn!(
                    "could not resolve TikTok profile @{handle} after login; session is kept and profile will be resolved on demand"
                );
            }
        }

        account::store_account(&self.paths, &account)?;
        *self.account.write() = Some(account.clone());
        self.toast(
            ToastLevel::Success,
            format!("Вход выполнен: @{}", account.username),
        );
        self.changed(ChangeScope::All);
        Ok(account)
    }

    /// Returns true when the stored session is still accepted by TikTok.
    pub async fn check_tiktok_session(&self) -> Result<bool> {
        let header = match self.account_cookie_header() {
            Some(h) => h,
            None => return Ok(false),
        };
        let settings = self.settings();
        let native = crate::extract::native::NativeClient::new(settings.proxy.as_deref())?;
        match native.fetch_account_info(&header).await? {
            Some(info) => {
                let mut guard = self.account.write();
                if let Some(acc) = guard.as_mut() {
                    let mut changed = false;
                    if let Some(uid) = info.user_id {
                        if acc.user_id.as_deref() != Some(uid.as_str()) {
                            acc.user_id = Some(uid);
                            changed = true;
                        }
                    }
                    if info.sec_uid.is_some() && acc.sec_uid != info.sec_uid {
                        acc.sec_uid = info.sec_uid;
                        changed = true;
                    }
                    if info.nickname.is_some() && acc.nickname != info.nickname {
                        acc.nickname = info.nickname;
                        changed = true;
                    }
                    if info.avatar_url.is_some() && acc.avatar_url != info.avatar_url {
                        acc.avatar_url = info.avatar_url;
                        changed = true;
                    }
                    if let Some(real) = info
                        .username
                        .as_deref()
                        .and_then(account::normalize_username)
                    {
                        if !acc.username.eq_ignore_ascii_case(&real) {
                            acc.username = real;
                            changed = true;
                        }
                    }
                    if changed {
                        if let Some(account) = guard.as_ref() {
                            let _ = account::store_account(&self.paths, account);
                        }
                    }
                }
                Ok(true)
            }
            None => Ok(false),
        }
    }

    pub fn logout_tiktok(&self) {
        account::remove_account_files(&self.paths);
        *self.account.write() = None;
        self.toast(ToastLevel::Info, "Вы вышли из аккаунта TikTok");
        self.changed(ChangeScope::All);
    }

    /// Create (or return an existing) subscription for the logged-in account's
    /// liked or saved videos and queue it for synchronization.
    pub fn add_account_collection(&self, kind: SubscriptionKind) -> Result<(Subscription, bool)> {
        let account = self
            .account()
            .ok_or_else(|| anyhow::anyhow!("Войдите в аккаунт TikTok."))?;
        if !matches!(kind, SubscriptionKind::Liked | SubscriptionKind::Favorites) {
            bail!("Этот тип коллекции не относится к аккаунту.");
        }
        let username = account.username.clone();
        let conn = self.pool.get()?;
        if let Some(existing) = store::find_subscription_by_name(&conn, kind, &username)? {
            let job = store::enqueue_job(
                &conn,
                Some(&existing.id),
                None,
                JobKind::Sync,
                None,
                PRIORITY_MANUAL_SYNC,
                10,
            )?;
            drop(conn);
            self.work_notify.notify_waiters();
            self.changed(ChangeScope::All);
            tracing::info!(
                "account collection {} re-queued as sync job {job}",
                existing.id
            );
            return Ok((existing, false));
        }
        let (title, url) = match kind {
            SubscriptionKind::Liked => (
                format!("Понравившиеся @{username}"),
                format!("https://www.tiktok.com/@{username}/liked"),
            ),
            SubscriptionKind::Favorites => (
                format!("Сохранённые @{username}"),
                "https://www.tiktok.com/favorites".to_string(),
            ),
            _ => unreachable!(),
        };
        let new = NewSubscription {
            kind,
            name: username.clone(),
            title: Some(title),
            url,
            folder_name: None,
            avatar_url: account.avatar_url.clone(),
            external_id: account.sec_uid.clone(),
            pinned: true,
            auto_update: None,
            download_without_interruptions: false,
            include_feed: false,
            include_liked: kind == SubscriptionKind::Liked,
            include_favorites: kind == SubscriptionKind::Favorites,
            metadata: serde_json::json!({"account": username, "userId": account.user_id}),
            source: "account".into(),
            legacy_id: None,
            legacy_raw: None,
        };
        let sub = store::insert_subscription(&conn, &new)?;
        let job = store::enqueue_job(
            &conn,
            Some(&sub.id),
            None,
            JobKind::Sync,
            None,
            PRIORITY_MANUAL_SYNC,
            10,
        )?;
        drop(conn);
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::All);
        tracing::info!("account collection {} queued as sync job {job}", sub.id);
        Ok((sub, true))
    }

    // -----------------------------------------------------------------------
    // Public subscription / media / queue API
    // -----------------------------------------------------------------------

    pub fn create_subscription(&self, new: NewSubscription) -> Result<Subscription> {
        let conn = self.pool.get()?;
        if let Some(existing) = store::find_subscription_by_name(&conn, new.kind, &new.name)? {
            return Ok(existing);
        }
        let sub = store::insert_subscription(&conn, &new)?;
        self.changed(ChangeScope::All);
        Ok(sub)
    }

    /// Parse raw user input and add a subscription. `customize` lets the UI
    /// apply the advanced options from the add form.
    pub fn add_subscription_from_input(
        &self,
        input: &str,
        customize: impl FnOnce(&mut NewSubscription),
    ) -> Result<(Subscription, bool)> {
        let target = crate::target::parse_target(input)?;
        let mut new = NewSubscription::from_target(target);
        customize(&mut new);
        let conn = self.pool.get()?;
        if let Some(existing) = store::find_subscription_by_name(&conn, new.kind, &new.name)? {
            return Ok((existing, false));
        }
        ensure_kind_supported_for_new(new.kind)?;
        let sub = store::insert_subscription(&conn, &new)?;
        let job = store::enqueue_job(
            &conn,
            Some(&sub.id),
            None,
            JobKind::Sync,
            None,
            PRIORITY_MANUAL_SYNC,
            10,
        )?;
        tracing::info!("subscription {} queued as sync job {job}", sub.id);
        drop(conn);
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::All);
        Ok((sub, true))
    }

    pub fn ensure_kind_supported(kind: SubscriptionKind) -> Result<()> {
        ensure_kind_supported_for_new(kind)
    }

    pub fn toggle_pinned(&self, id: &str) -> Result<bool> {
        let conn = self.pool.get()?;
        let sub = store::get_subscription(&conn, id)?.context("Подписка не найдена")?;
        let updated = Subscription {
            pinned: !sub.pinned,
            ..sub
        };
        store::update_subscription(&conn, &updated)?;
        self.changed(ChangeScope::Subscriptions);
        Ok(updated.pinned)
    }

    pub fn set_download_without_interruptions(&self, id: &str, value: bool) -> Result<()> {
        let conn = self.pool.get()?;
        let sub = store::get_subscription(&conn, id)?.context("Подписка не найдена")?;
        let updated = Subscription {
            download_without_interruptions: value,
            ..sub
        };
        store::update_subscription(&conn, &updated)?;
        self.changed(ChangeScope::Subscriptions);
        Ok(())
    }

    pub fn update_subscription_details(
        &self,
        id: &str,
        title: Option<String>,
        folder_name: Option<String>,
        auto_update: Option<Option<bool>>,
    ) -> Result<Subscription> {
        let conn = self.pool.get()?;
        let sub = store::get_subscription(&conn, id)?.context("Подписка не найдена")?;
        let mut updated = sub;
        if let Some(title) = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
        {
            updated.title = title;
        }
        if let Some(folder) = folder_name
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
        {
            updated.folder_name = crate::paths::safe_file_component(&folder, 80);
        }
        if let Some(auto) = auto_update {
            updated.auto_update = auto;
        }
        store::update_subscription(&conn, &updated)?;
        self.changed(ChangeScope::All);
        Ok(updated)
    }

    pub fn delete_subscription(&self, id: &str, delete_files: bool) -> Result<bool> {
        let conn = self.pool.get()?;
        let Some(sub) = store::get_subscription(&conn, id)? else {
            return Ok(false);
        };
        let paths: Vec<String> = {
            let mut stmt = conn.prepare("SELECT DISTINCT \"filePath\" FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"filePath\" IS NOT NULL")?;
            let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        store::delete_subscription(&conn, id)?;
        drop(conn);
        if delete_files {
            for file in paths {
                let _ = std::fs::remove_file(&file);
            }
            let folder = self.settings().output_dir.join(&sub.folder_name);
            if folder.is_dir() {
                // Only remove the subscription folder itself, and only when it
                // is inside the configured output directory.
                let out = self.settings().output_dir;
                if folder.starts_with(&out) && folder != out {
                    let _ = std::fs::remove_dir_all(&folder);
                }
            }
        }
        self.changed(ChangeScope::All);
        Ok(true)
    }

    /// Enqueue a manual sync for one subscription. Returns the queue job id.
    pub fn sync_subscription(&self, id: &str, full_resync: bool) -> Result<i64> {
        let conn = self.pool.get()?;
        let sub = store::get_subscription(&conn, id)?.context("Подписка не найдена")?;
        ensure_kind_supported_for_new(sub.kind)?;
        if full_resync && sub.fully_downloaded {
            conn.execute(
                "UPDATE \"Subscriptions\" SET \"fullyDownloaded\" = 0, \"earliestMediaReached\" = NULL, \"updatedAt\" = ?2 WHERE \"id\" = ?1",
                rusqlite::params![id, db::now()],
            )?;
        }
        let job = store::enqueue_job(
            &conn,
            Some(&sub.id),
            None,
            JobKind::Sync,
            None,
            PRIORITY_MANUAL_SYNC,
            10,
        )?;
        // A queued sync means pending downloads should start right after it.
        drop(conn);
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::Queue);
        Ok(job)
    }

    /// Enqueue pending media for a subscription. `limit = None` downloads
    /// everything; `Some(n)` downloads the next batch.
    pub fn download_pending(&self, id: &str, limit: Option<usize>, priority: i64) -> Result<usize> {
        let mut conn = self.pool.get()?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let max_attempts = self.settings().max_retries as i64;
        let count = store::enqueue_pending_media(&tx, id, limit, priority, max_attempts)?;
        store::refresh_fully_downloaded(&tx, id)?;
        tx.commit()?;
        drop(conn);
        if count > 0 {
            self.work_notify.notify_waiters();
            self.changed(ChangeScope::All);
        }
        Ok(count)
    }

    /// Enqueue sync and then download all remaining pending items (the "Скачать всё" action).
    pub fn download_all_now(&self, id: &str) -> Result<()> {
        let count = self.download_pending(id, None, PRIORITY_MANUAL_DOWNLOAD)?;
        if count == 0 {
            self.sync_subscription(id, false)?;
        }
        Ok(())
    }

    pub fn sync_all(&self, pinned_only: bool, priority: i64) -> Result<usize> {
        let conn = self.pool.get()?;
        let views = store::list_subscriptions(&conn, None, true)?;
        let mut count = 0;
        for view in views {
            let sub = view.subscription;
            if pinned_only && !sub.pinned {
                continue;
            }
            if ensure_kind_supported_for_new(sub.kind).is_err() {
                continue;
            }
            if store::enqueue_job(
                &conn,
                Some(&sub.id),
                None,
                JobKind::Sync,
                None,
                priority,
                10,
            )
            .is_ok()
            {
                count += 1;
            }
        }
        drop(conn);
        if count > 0 {
            self.work_notify.notify_waiters();
            self.changed(ChangeScope::All);
        }
        Ok(count)
    }

    pub fn retry_media(&self, media_id: &str) -> Result<i64> {
        let conn = self.pool.get()?;
        let media = store::get_media(&conn, media_id)?.context("Видео не найдено")?;
        let job = store::enqueue_job(
            &conn,
            Some(&media.subscription_id),
            Some(&media.id),
            JobKind::Download,
            None,
            PRIORITY_MANUAL_DOWNLOAD,
            self.settings().max_retries as i64,
        )?;
        drop(conn);
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::All);
        Ok(job)
    }

    pub fn delete_media(&self, ids: &[String], delete_files: bool) -> Result<usize> {
        let conn = self.pool.get()?;
        let mut deleted = Vec::new();
        let mut sub_ids = Vec::new();
        for id in ids {
            if let Some(item) = store::delete_media(&conn, id)? {
                sub_ids.push(item.subscription_id.clone());
                deleted.push(item);
            }
        }
        for sid in sub_ids {
            let _ = store::refresh_fully_downloaded(&conn, &sid);
        }
        drop(conn);
        if delete_files {
            for item in &deleted {
                if let Some(path) = &item.file_path {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        if !deleted.is_empty() {
            self.changed(ChangeScope::All);
        }
        Ok(deleted.len())
    }

    pub fn toggle_favorite(&self, id: &str) -> Result<bool> {
        let conn = self.pool.get()?;
        let value = store::toggle_media_favorite(&conn, id)?;
        drop(conn);
        self.changed(ChangeScope::Library);
        Ok(value)
    }

    pub fn enqueue_watermark(&self, ids: &[String], priority: i64) -> Result<usize> {
        let conn = self.pool.get()?;
        let max_attempts = self.settings().max_retries as i64;
        let mut count = 0;
        for id in ids {
            let Some(media) = store::get_media(&conn, id)? else {
                continue;
            };
            if media.status != MediaStatus::Done || media.file_path.is_none() {
                continue;
            }
            if media.watermark_removed {
                continue;
            }
            store::enqueue_job(
                &conn,
                Some(&media.subscription_id),
                Some(id),
                JobKind::Watermark,
                None,
                priority,
                max_attempts,
            )?;
            count += 1;
        }
        drop(conn);
        if count > 0 {
            self.work_notify.notify_waiters();
            self.changed(ChangeScope::Queue);
        }
        Ok(count)
    }

    pub fn cancel_job(&self, job_id: i64) -> Result<bool> {
        let conn = self.pool.get()?;
        let ok = store::cancel_job(&conn, job_id)?;
        drop(conn);
        if ok {
            self.changed(ChangeScope::All);
        }
        Ok(ok)
    }

    pub fn retry_job(&self, job_id: i64) -> Result<bool> {
        let conn = self.pool.get()?;
        let ok = store::retry_job(&conn, job_id)?;
        drop(conn);
        if ok {
            self.work_notify.notify_waiters();
            self.changed(ChangeScope::All);
        }
        Ok(ok)
    }

    pub fn clear_finished_jobs(&self) -> Result<usize> {
        let conn = self.pool.get()?;
        let n = store::clear_finished_jobs(&conn)?;
        drop(conn);
        if n > 0 {
            self.changed(ChangeScope::Queue);
        }
        Ok(n)
    }

    pub fn queue_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn pause_queue(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::Queue);
    }

    pub fn dashboard(&self) -> Result<DashboardStats> {
        let conn = self.pool.get()?;
        let mut stats = store::dashboard_stats(&conn, self.settings().auto_update)?;
        let downloaded: i64 = conn.query_row(
            "SELECT COALESCE(SUM(\"fileSize\"), 0) FROM \"Media\" WHERE \"status\" = 'done'",
            [],
            |r| r.get(0),
        )?;
        stats.downloaded_bytes = downloaded;
        Ok(stats)
    }

    /// Import a legacy 4K Tokkit database/export or a TikLoad backup.
    pub async fn import_file(
        &self,
        path: PathBuf,
        options: ImportOptions,
    ) -> Result<ImportSummary> {
        let pool = self.pool.clone();
        let paths = self.paths.clone();
        let output_dir = self.settings().output_dir;
        let summary = tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().context("cannot get DB connection")?;
            crate::import::import_file(&mut conn, &path, &options, &paths, &output_dir)
        })
        .await
        .context("import task panicked")??;
        self.work_notify.notify_waiters();
        self.changed(ChangeScope::All);
        Ok(summary)
    }

    pub async fn inspect_file(path: PathBuf) -> Result<ImportPreview> {
        tokio::task::spawn_blocking(move || crate::import::inspect_file(&path))
            .await
            .context("inspect task panicked")?
    }

    pub async fn ensure_ytdlp_installed(&self) -> Result<PathBuf> {
        let settings = self.settings();
        if let Some(path) = ytdlp::locate_ytdlp(&self.paths, &settings) {
            return Ok(path);
        }
        let _guard = self.ytdlp_lock.lock().await;
        if let Some(path) = ytdlp::locate_ytdlp(&self.paths, &settings) {
            return Ok(path);
        }
        self.toast(
            ToastLevel::Info,
            "yt-dlp не найден — скачиваю официальную сборку…",
        );
        let result = ytdlp::install_ytdlp(&self.paths, &self.http()).await;
        match &result {
            Ok(path) => {
                tracing::info!("installed yt-dlp at {}", path.display());
                self.toast(ToastLevel::Success, "yt-dlp установлен и готов к работе");
                self.changed(ChangeScope::Settings);
            }
            Err(e) => self.toast(
                ToastLevel::Error,
                format!("Не удалось установить yt-dlp: {e:#}"),
            ),
        }
        result
    }

    // -----------------------------------------------------------------------
    // Worker loop
    // -----------------------------------------------------------------------

    async fn worker_loop(&self, worker_id: String) {
        let mut sem_rx = self.workers_sem.subscribe();
        loop {
            if self.shutdown.is_cancelled() {
                break;
            }
            if self.paused.load(Ordering::SeqCst) {
                tokio::select! {
                    _ = self.shutdown.cancelled() => break,
                    _ = self.work_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
                continue;
            }

            // Wait for a concurrency slot using the *current* semaphore. If the
            // worker count is changed while we wait, switch to the new one.
            let semaphore = {
                let permit = loop {
                    let sem = sem_rx.borrow_and_update().clone();
                    tokio::select! {
                        biased;
                        _ = self.shutdown.cancelled() => break None,
                        changed = sem_rx.changed() => {
                            if changed.is_err() { break None; }
                            continue;
                        }
                        permit = sem.acquire_owned() => break permit.ok(),
                    }
                };
                match permit {
                    Some(p) => p,
                    None => break,
                }
            };
            if self.paused.load(Ordering::SeqCst) {
                drop(semaphore);
                continue;
            }

            let claimed = {
                let conn = match self.pool.get() {
                    Ok(c) => c,
                    Err(_) => {
                        drop(semaphore);
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                };
                store::claim_next_job(&conn, &worker_id, JOB_LEASE_SECS)
            };
            match claimed {
                Ok(Some(job)) => {
                    let job_id = job.id;
                    self.process_job(job, &worker_id).await;
                    tracing::debug!("worker {worker_id} finished job {job_id}");
                    drop(semaphore);
                    self.changed(ChangeScope::All);
                }
                Ok(None) => {
                    drop(semaphore);
                    tokio::select! {
                        _ = self.shutdown.cancelled() => break,
                        _ = self.work_notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_millis(1200)) => {}
                    }
                }
                Err(e) => {
                    tracing::warn!("claim job failed: {e:#}");
                    drop(semaphore);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }
            }
        }
    }

    async fn process_job(&self, job: QueueJob, worker_id: &str) {
        // Lease heartbeat: keeps long downloads owned by this worker.
        let heartbeat = {
            let pool = self.pool.clone();
            let job_id = job.id;
            let worker_id = worker_id.to_string();
            let shutdown = self.shutdown.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = shutdown.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_secs(35)) => {}
                    }
                    let Ok(conn) = pool.get() else { continue };
                    let _ = store::update_job_lease(
                        &conn,
                        job_id,
                        &worker_id,
                        db::now() + JOB_LEASE_SECS,
                    );
                }
            })
        };

        let outcome: std::result::Result<String, JobFailure> = match job.kind {
            JobKind::Sync => self.run_sync_job(&job).await,
            JobKind::Download => self.run_download_job(&job).await,
            JobKind::Watermark => self.run_watermark_job(&job).await,
            JobKind::RefreshMeta => Ok("Метаданные обновлены".into()),
        };
        heartbeat.abort();

        let Ok(conn) = self.pool.get() else { return };
        match outcome {
            Ok(message) => {
                let _ = store::complete_job(&conn, job.id, Some(&message));
            }
            Err(failure) if failure.message.is_empty() => {
                let _ = store::complete_job(&conn, job.id, Some("Готово"));
            }
            Err(failure) => {
                let will_retry =
                    store::fail_job(&conn, job.id, &failure.message, failure.retryable)
                        .unwrap_or(false);
                tracing::warn!(
                    "job {} ({:?}) attempt failed (retry={will_retry}): {}",
                    job.id,
                    job.kind,
                    truncate_event(&failure.message)
                );
                if will_retry {
                    self.toast(
                        ToastLevel::Warning,
                        format!(
                            "{}: {} Повторяю попытку…",
                            job.kind.label_ru(),
                            truncate_event(&failure.message)
                        ),
                    );
                } else {
                    match job.kind {
                        JobKind::Download => {
                            if let Some(mid) = &job.media_id {
                                let _ = store::set_media_status(
                                    &conn,
                                    mid,
                                    MediaStatus::Failed,
                                    Some(&failure.message),
                                );
                            }
                        }
                        JobKind::Sync => {
                            if let Some(sid) = &job.subscription_id {
                                let _ = store::set_subscription_error(
                                    &conn,
                                    sid,
                                    Some(&failure.message),
                                );
                            }
                        }
                        _ => {}
                    }
                    self.toast(
                        ToastLevel::Error,
                        format!(
                            "{}: {}",
                            job.kind.label_ru(),
                            truncate_event(&failure.message)
                        ),
                    );
                }
                // Drop the connection before notifying workers/UI.
                drop(conn);
                self.work_notify.notify_waiters();
                return;
            }
        }
        drop(conn);
        self.work_notify.notify_waiters();
    }

    // -----------------------------------------------------------------------
    // Job implementations
    // -----------------------------------------------------------------------

    async fn ensure_ytdlp_binary(
        &self,
        settings: &Settings,
    ) -> std::result::Result<PathBuf, JobFailure> {
        if let Some(path) = ytdlp::locate_ytdlp(&self.paths, settings) {
            return Ok(path);
        }
        let _guard = self.ytdlp_lock.lock().await;
        if let Some(path) = ytdlp::locate_ytdlp(&self.paths, settings) {
            return Ok(path);
        }
        self.toast(
            ToastLevel::Info,
            "yt-dlp не найден — скачиваю официальную сборку…",
        );
        let path = ytdlp::install_ytdlp(&self.paths, &self.http())
            .await
            .map_err(|e| JobFailure::new(format!("Не удалось установить yt-dlp: {e:#}"), true))?;
        self.toast(ToastLevel::Success, "yt-dlp установлен и готов к работе");
        self.changed(ChangeScope::Settings);
        Ok(path)
    }

    async fn run_sync_job(&self, job: &QueueJob) -> std::result::Result<String, JobFailure> {
        let sub_id = job
            .subscription_id
            .clone()
            .ok_or_else(|| JobFailure::new("У задания нет подписки", false))?;
        let sub = {
            let conn = self.pool.get().map_err(JobFailure::from)?;
            store::get_subscription(&conn, &sub_id)
                .map_err(JobFailure::from)?
                .ok_or_else(|| JobFailure::new("Подписка была удалена", false))?
        };
        let settings = self.settings();
        // Media downloads always need yt-dlp; install it before any sync so the
        // following download jobs don't race on installation.
        self.ensure_ytdlp_binary(&settings).await?;
        let incremental = sub.fully_downloaded && sub.last_checked_at.is_some();
        let session = self.account_session();
        let extractor = Extractor::new(self.paths.clone(), settings.clone(), session)
            .map_err(|e| JobFailure::new(format!("Ошибка сетевого клиента: {e:#}"), true))?;
        let result = extractor.extract(&sub, incremental).await.map_err(|e| {
            JobFailure::new(format!("{e:#}"), !is_permanent_error(&format!("{e:#}")))
        })?;
        if result.items.is_empty() {
            return Err(JobFailure::new("Источник не вернул ни одного видео", true));
        }

        let ts = db::now();
        let is_manual = job.priority >= 50;
        let download_priority = if is_manual {
            PRIORITY_MANUAL_DOWNLOAD
        } else {
            45
        };
        let mut conn = self.pool.get().map_err(JobFailure::from)?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(JobFailure::from)?;

        // An incremental refresh intentionally fetches only the newest page(s);
        // for bookkeeping purposes that is a complete check of the known feed.
        let effective_complete = result.complete || incremental;
        let mut new_items = 0usize;
        let mut oldest_create: Option<i64> = None;
        let mut newest_id: Option<String> = None;
        for remote in &result.items {
            if let Some(create) = remote.create_time {
                oldest_create = Some(oldest_create.map(|c| c.min(create)).unwrap_or(create));
            }
            let (media, is_new) =
                store::upsert_remote_media(&tx, &sub_id, remote).map_err(JobFailure::from)?;
            if is_new {
                new_items += 1;
            }
            if newest_id.is_none() {
                newest_id = Some(media.platform_id);
            }
        }

        // Merge warnings for the UI / logs.
        for warning in &result.warnings {
            tracing::info!("sync {}: {warning}", sub.name);
        }

        // Build bookkeeping metadata (preserve previous keys).
        let mut meta = sub.metadata.clone();
        if !meta.is_object() {
            meta = serde_json::json!({});
        }
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("lastProvider".into(), serde_json::json!(result.provider));
            obj.insert(
                "lastSyncCount".into(),
                serde_json::json!(result.items.len()),
            );
            obj.insert(
                "lastSyncComplete".into(),
                serde_json::json!(effective_complete),
            );
            obj.insert("lastSyncIncremental".into(), serde_json::json!(incremental));
            obj.insert("lastScanAt".into(), serde_json::json!(ts));
            if let Some(bio) = &result.profile.bio {
                obj.insert("bio".into(), serde_json::json!(bio));
            }
            if !result.warnings.is_empty() {
                obj.insert("lastWarnings".into(), serde_json::json!(result.warnings));
            }
        }
        let profile_title = result
            .profile
            .title
            .as_ref()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && !t.starts_with("ERROR:"));
        let earliest = if effective_complete {
            oldest_create
        } else {
            None
        };
        let bookkeeping = SyncBookkeeping {
            title: profile_title,
            avatar_url: result
                .profile
                .avatar_url
                .clone()
                .or_else(|| sub.avatar_url.clone()),
            external_id: result
                .profile
                .external_id
                .clone()
                .or_else(|| sub.external_id.clone()),
            earliest_media_reached: earliest,
            fully_downloaded: false, // computed right after queueing
            last_media_id: newest_id.clone().or_else(|| sub.last_media_id.clone()),
            checked_at: ts,
            last_error: None,
            metadata: meta,
        };
        store::apply_sync_result(&tx, &sub_id, &bookkeeping).map_err(JobFailure::from)?;

        let batch_limit = if sub.download_without_interruptions {
            None
        } else {
            Some(settings.batch_size.max(1) as usize)
        };
        let queued = store::enqueue_pending_media(
            &tx,
            &sub_id,
            batch_limit,
            download_priority,
            settings.max_retries as i64,
        )
        .map_err(JobFailure::from)?;

        let outstanding: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM \"Media\" WHERE \"subscriptionId\" = ?1 AND \"status\" NOT IN ('done','skipped')",
                [&sub_id],
                |r| r.get(0),
            )
            .map_err(JobFailure::from)?;
        let fully = effective_complete && outstanding == 0;
        tx.execute(
            "UPDATE \"Subscriptions\" SET \"fullyDownloaded\" = ?2, \"updatedAt\" = ?3 WHERE \"id\" = ?1",
            rusqlite::params![sub_id, fully as i64, ts],
        )
        .map_err(JobFailure::from)?;
        tx.commit().map_err(JobFailure::from)?;
        drop(conn);
        if queued > 0 {
            self.work_notify.notify_waiters();
        }
        let total = result.items.len();
        let message = if queued > 0 {
            format!("Найдено {total} видео (новых: {new_items}), поставлено в очередь: {queued}")
        } else {
            format!("Проверено {total} видео, новых нет")
        };
        Ok(message)
    }

    async fn run_download_job(&self, job: &QueueJob) -> std::result::Result<String, JobFailure> {
        let media_id = job
            .media_id
            .clone()
            .ok_or_else(|| JobFailure::new("У задания нет видео", false))?;
        let (media, sub) = {
            let conn = self.pool.get().map_err(JobFailure::from)?;
            let media = store::get_media(&conn, &media_id)
                .map_err(JobFailure::from)?
                .ok_or_else(|| JobFailure::new("Видео было удалено из библиотеки", false))?;
            let sub = store::get_subscription(&conn, &media.subscription_id)
                .map_err(JobFailure::from)?
                .ok_or_else(|| JobFailure::new("Подписка была удалена", false))?;
            (media, sub)
        };
        let settings = self.settings();
        let binary = self.ensure_ytdlp_binary(&settings).await?;
        let mut net = YtDlpNetwork::from_settings(binary, &settings);
        ytdlp::apply_account_cookies(&mut net, &self.paths);
        let http = self.http();
        let pool = self.pool.clone();
        let events = self.events.clone();
        let job_id = job.id;
        let mid = media.id.clone();
        let on_progress = move |update: ProgressUpdate| {
            if let Ok(conn) = pool.get() {
                let _ = store::set_job_progress(
                    &conn,
                    job_id,
                    update.progress,
                    update.downloaded_bytes,
                    update.total_bytes,
                    update.speed_bps,
                    None,
                );
                let _ = store::set_media_progress(
                    &conn,
                    &mid,
                    update.progress,
                    update.downloaded_bytes,
                    update.total_bytes,
                    Some(update.speed_bps),
                );
            }
            let _ = events.send(EngineEvent::JobProgress {
                job_id,
                progress: update.progress,
                downloaded_bytes: update.downloaded_bytes,
                total_bytes: update.total_bytes,
                speed_bps: update.speed_bps,
            });
        };

        let completion = downloader::download_media(
            &self.paths,
            &settings,
            &net,
            &http,
            &sub,
            &media,
            on_progress,
        )
        .await
        .map_err(|f| JobFailure::new(f.message, f.retryable))?;
        let has_watermark = completion.has_watermark;
        let file_name = completion.file_name.clone();
        {
            let mut conn = self.pool.get().map_err(JobFailure::from)?;
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(JobFailure::from)?;
            store::complete_media(&tx, &media_id, &completion).map_err(JobFailure::from)?;
            store::refresh_fully_downloaded(&tx, &sub.id).map_err(JobFailure::from)?;
            if settings.auto_remove_watermark && has_watermark {
                let _ = store::enqueue_job(
                    &tx,
                    Some(&sub.id),
                    Some(&media_id),
                    JobKind::Watermark,
                    None,
                    70,
                    settings.max_retries as i64,
                );
            }
            tx.commit().map_err(JobFailure::from)?;
        }
        self.changed(ChangeScope::All);
        Ok(format!("Сохранено: {file_name}"))
    }

    async fn run_watermark_job(&self, job: &QueueJob) -> std::result::Result<String, JobFailure> {
        let media_id = job
            .media_id
            .clone()
            .ok_or_else(|| JobFailure::new("У задания нет видео", false))?;
        let media = {
            let conn = self.pool.get().map_err(JobFailure::from)?;
            store::get_media(&conn, &media_id)
                .map_err(JobFailure::from)?
                .ok_or_else(|| JobFailure::new("Видео не найдено", false))?
        };
        let input = media
            .file_path
            .clone()
            .map(PathBuf::from)
            .ok_or_else(|| JobFailure::new("У видео нет локального файла", false))?;
        if !input.is_file() {
            return Err(JobFailure::new(
                format!("Файл не найден: {}", input.display()),
                false,
            ));
        }
        let settings = self.settings();
        let ffmpeg = ytdlp::locate_ffmpeg(&self.paths, &settings).ok_or_else(|| {
            JobFailure::new(
                "FFmpeg не найден. Откройте «Настройки» → «Инструменты» и нажмите «Установить недостающие».",
                false,
            )
        })?;
        let output = watermark::remove_watermark(&ffmpeg, &input)
            .await
            .map_err(|e| {
                JobFailure::new(format!("Не удалось удалить водяной знак: {e:#}"), false)
            })?;
        let size = store::file_size_of(&output);
        let name = output
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("video_nowm.mp4")
            .to_string();
        {
            let conn = self.pool.get().map_err(JobFailure::from)?;
            store::update_media_watermark(&conn, &media_id, &output.to_string_lossy(), &name, size)
                .map_err(JobFailure::from)?;
        }
        Ok(format!("Водяной знак удалён: {name}"))
    }

    // -----------------------------------------------------------------------
    // Auto-update scheduler
    // -----------------------------------------------------------------------

    async fn scheduler_loop(&self) {
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            }
            // Safety net for jobs whose worker lease expired unexpectedly.
            if let Ok(conn) = self.pool.get() {
                if store::recover_expired_leases(&conn).unwrap_or(0) > 0 {
                    self.work_notify.notify_waiters();
                    self.changed(ChangeScope::Queue);
                }
            }
            if self.paused.load(Ordering::SeqCst) {
                continue;
            }
            let settings = self.settings();
            if settings.auto_update == AutoUpdateMode::Disabled {
                continue;
            }
            let now = db::now();
            let interval = (settings.auto_update_interval_hours.max(1) as i64) * 3600;
            let Ok(conn) = self.pool.get() else { continue };
            let Ok(views) = store::list_subscriptions(&conn, None, true) else {
                continue;
            };
            let mut queued = 0usize;
            for view in views {
                let sub = view.subscription;
                if ensure_kind_supported_for_new(sub.kind).is_err() {
                    continue;
                }
                let included = match settings.auto_update {
                    AutoUpdateMode::Disabled => false,
                    AutoUpdateMode::Pinned => sub.pinned || sub.auto_update == Some(true),
                    AutoUpdateMode::All => sub.auto_update != Some(false),
                };
                if !included || sub.auto_update == Some(false) {
                    continue;
                }
                let last_activity = sub
                    .last_checked_at
                    .unwrap_or(0)
                    .max(sub.last_job_at.unwrap_or(0));
                if last_activity > 0 && now - last_activity < interval {
                    continue;
                }
                // Do not pile up auto jobs for a subscription that already has one waiting.
                let has_active: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM \"DownloadQueue\" WHERE \"kind\" = 'sync' AND \"subscriptionId\" = ?1 AND \"state\" IN ('queued','running'))",
                        [&sub.id],
                        |r| r.get::<_, i64>(0),
                    )
                    .map(|v| v != 0)
                    .unwrap_or(false);
                if has_active {
                    continue;
                }
                if store::enqueue_job(
                    &conn,
                    Some(&sub.id),
                    None,
                    JobKind::Sync,
                    None,
                    PRIORITY_AUTO_SYNC,
                    10,
                )
                .is_ok()
                {
                    queued += 1;
                }
            }
            drop(conn);
            if queued > 0 {
                tracing::info!("auto-update queued {queued} subscription(s)");
                self.work_notify.notify_waiters();
                self.changed(ChangeScope::Queue);
            }
        }
    }
}

fn truncate_event(message: &str) -> String {
    if message.chars().count() <= 140 {
        message.to_string()
    } else {
        message.chars().take(137).collect::<String>() + "…"
    }
}

fn ensure_kind_supported_for_new(kind: SubscriptionKind) -> Result<()> {
    match kind {
        SubscriptionKind::User
        | SubscriptionKind::Hashtag
        | SubscriptionKind::Sound
        | SubscriptionKind::Video
        | SubscriptionKind::Collection
        | SubscriptionKind::Liked
        | SubscriptionKind::Favorites => Ok(()),
        SubscriptionKind::Trending => bail!(
            "Лента трендов TikTok не имеет стабильного публичного API. Добавьте аккаунт, хэштег или звук."
        ),
    }
}

pub fn build_http_client(proxy: Option<&str>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");
    if let Some(proxy) = proxy.map(str::trim).filter(|p| !p.is_empty()) {
        builder = builder.proxy(
            reqwest::Proxy::all(proxy).with_context(|| format!("некорректный прокси {proxy}"))?,
        );
    }
    builder.build().context("cannot build HTTP client")
}

fn expand_tilde(path: &std::path::Path) -> Result<PathBuf> {
    let raw = path.to_string_lossy();
    if raw == "~" || raw.starts_with("~/") {
        if let Some(user) = directories::UserDirs::new() {
            let rest = raw.trim_start_matches('~').trim_start_matches('/');
            return Ok(if rest.is_empty() {
                user.home_dir().to_path_buf()
            } else {
                user.home_dir().join(rest)
            });
        }
    }
    Ok(path.to_path_buf())
}
