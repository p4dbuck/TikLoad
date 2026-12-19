//! Developer smoke test: add a subscription through the real engine workers and
//! wait until the queue drains. Usage:
//!
//! ```text
//! TIKLOAD_HOME=/tmp/tikload-smoke YT_DLP_PATH=/path/to/yt-dlp \
//!   cargo run -p tokload-core --example smoke -- https://www.tiktok.com/@tiktok
//! ```
//!

use anyhow::Result;
use std::time::Duration;
use tokload_core::{AppPaths, Engine, JobState, NewSubscription, Settings};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info,tokload_core=debug")
        .init();
    let input = std::env::args()
        .nth(1)
        .expect("usage: smoke <tiktok url|@handle|#tag> [batch]");
    let home = std::env::var("TIKLOAD_HOME").unwrap_or_else(|_| "/tmp/tikload-smoke".into());
    let paths = AppPaths::with_output(&home, format!("{home}/output"));
    let engine = Engine::open(paths).await?;
    let settings = engine.settings();
    // Keep the smoke run small: download at most `batch` items and don't auto-update.
    let mut new_settings = Settings {
        batch_size: 1000,
        auto_update: tokload_core::AutoUpdateMode::Disabled,
        concurrent_workers: 3,
        ..settings
    };
    new_settings.output_dir_initialized = true;
    engine.update_settings(new_settings, true)?;

    let (sub, added) =
        engine.add_subscription_from_input(&input, |new: &mut NewSubscription| {
            new.download_without_interruptions = false;
        })?;
    println!("subscription: {} ({}) added={added}", sub.id, sub.url);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(240);
    let mut last = String::new();
    loop {
        let (stats, jobs) = {
            let conn = engine.pool.get()?;
            (
                tokload_core::store::queue_stats(&conn)?,
                tokload_core::store::list_jobs(&conn, true, 20)?,
            )
        };
        let line = format!(
            "queue: queued={} running={} done={} failed={} cancelled={} speed={}KB/s",
            stats.queued,
            stats.running,
            stats.done,
            stats.failed,
            stats.cancelled,
            stats.speed_bps / 1024
        );
        if line != last {
            println!("{line}");
            last = line;
        }
        let active = jobs
            .iter()
            .any(|j| matches!(j.state, JobState::Queued | JobState::Running));
        if !active && engine.dashboard()?.subscriptions > 0 {
            let done_once = stats.done + stats.failed + stats.cancelled > 0 || stats.queued == 0;
            if done_once {
                break;
            }
        }
        if tokio::time::Instant::now() > deadline {
            println!("timeout waiting for queue");
            break;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    let conn = engine.pool.get()?;
    let views = tokload_core::store::list_subscriptions(&conn, None, true)?;
    for v in &views {
        println!(
            "sub {}: title={:?} total={} done={} pending={} failed={} active={} fully={} error={:?}",
            v.subscription.name,
            v.subscription.title,
            v.total,
            v.done,
            v.pending,
            v.failed,
            v.active,
            v.subscription.fully_downloaded,
            v.subscription.last_error
        );
    }
    let media = tokload_core::store::list_media(
        &conn,
        &tokload_core::MediaQuery {
            limit: 10,
            ..Default::default()
        },
    )?;
    for m in &media {
        println!(
            "media {}: status={:?} progress={:.2} size={:?} file={:?} err={:?}",
            m.platform_id, m.status, m.progress, m.file_size, m.file_path, m.error
        );
    }
    let jobs = tokload_core::store::list_jobs(&conn, true, 30)?;
    for j in &jobs {
        println!(
            "job {} {:?} {:?} attempts={}/{} msg={:?} err={:?}",
            j.id, j.kind, j.state, j.attempts, j.max_attempts, j.message, j.error
        );
    }
    engine.shutdown();
    Ok(())
}
