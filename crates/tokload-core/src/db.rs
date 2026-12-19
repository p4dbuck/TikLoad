//! SQLite storage layer.
//!
//! The canonical schema intentionally follows 4K Tokkit naming conventions for
//! the core subscription fields (`Subscriptions`, `earliestMediaReached`,
//! `fullyDownloaded`, `downloadWithoutInterruptions`). That keeps importing
//! legacy databases and sharing field semantics straightforward, while the
//! extra tables add what a scalable downloader needs: normalized media,
//! a leased persistent job queue and import history.
//!
//! SQLite runs in WAL mode with a connection pool. Queue jobs are claimed with
//! a single atomic `UPDATE ... RETURNING`, so multiple workers (or even
//! several TikLoad processes sharing one data directory) never claim the same
//! job twice.

use anyhow::{Context, Result};
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;
use std::path::Path;
use std::time::Duration;

pub type DbPool = r2d2::Pool<SqliteConnectionManager>;
pub type DbConn = r2d2::PooledConnection<SqliteConnectionManager>;

pub const SCHEMA_VERSION: i32 = 2;

pub const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS "SchemaMigrations" (
    "version" INTEGER PRIMARY KEY NOT NULL,
    "appliedAt" INTEGER NOT NULL,
    "description" TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS "Settings" (
    "key" TEXT PRIMARY KEY NOT NULL,
    "value" TEXT NOT NULL,
    "updatedAt" INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS "Subscriptions" (
    "id" TEXT PRIMARY KEY NOT NULL,
    "type" TEXT NOT NULL,
    "name" TEXT NOT NULL,
    "title" TEXT NOT NULL DEFAULT '',
    "url" TEXT NOT NULL,
    "folderName" TEXT NOT NULL,
    "avatarUrl" TEXT,
    "externalId" TEXT,
    "pinned" INTEGER NOT NULL DEFAULT 0,
    "autoUpdate" INTEGER,
    "downloadWithoutInterruptions" INTEGER NOT NULL DEFAULT 0,
    "includeFeed" INTEGER NOT NULL DEFAULT 1,
    "includeLiked" INTEGER NOT NULL DEFAULT 0,
    "includeFavorites" INTEGER NOT NULL DEFAULT 0,
    "earliestMediaReached" INTEGER,
    "fullyDownloaded" INTEGER NOT NULL DEFAULT 0,
    "lastMediaId" TEXT,
    "lastCheckedAt" INTEGER,
    "lastJobAt" INTEGER,
    "lastError" TEXT,
    "metadataJson" TEXT NOT NULL DEFAULT '{}',
    "createdAt" INTEGER NOT NULL,
    "updatedAt" INTEGER NOT NULL,
    "source" TEXT NOT NULL DEFAULT 'app',
    "legacyId" TEXT,
    "legacyRaw" TEXT
);
CREATE INDEX IF NOT EXISTS "idxSubscriptionsTypeName" ON "Subscriptions" ("type", "name");
CREATE INDEX IF NOT EXISTS "idxSubscriptionsPinned" ON "Subscriptions" ("pinned");

CREATE TABLE IF NOT EXISTS "Media" (
    "id" TEXT PRIMARY KEY NOT NULL,
    "subscriptionId" TEXT NOT NULL,
    "platformId" TEXT NOT NULL,
    "type" TEXT NOT NULL DEFAULT 'video',
    "webUrl" TEXT NOT NULL DEFAULT '',
    "title" TEXT NOT NULL DEFAULT '',
    "description" TEXT NOT NULL DEFAULT '',
    "createTime" INTEGER,
    "authorId" TEXT,
    "authorName" TEXT,
    "authorNickname" TEXT,
    "musicId" TEXT,
    "musicTitle" TEXT,
    "musicAuthor" TEXT,
    "durationMs" INTEGER,
    "width" INTEGER,
    "height" INTEGER,
    "coverUrl" TEXT,
    "coverPath" TEXT,
    "filePath" TEXT,
    "fileName" TEXT,
    "fileSize" INTEGER,
    "resolution" TEXT,
    "hasWatermark" INTEGER NOT NULL DEFAULT 0,
    "watermarkRemoved" INTEGER NOT NULL DEFAULT 0,
    "captionsSaved" INTEGER NOT NULL DEFAULT 0,
    "isFavorite" INTEGER NOT NULL DEFAULT 0,
    "status" TEXT NOT NULL DEFAULT 'pending',
    "progress" REAL NOT NULL DEFAULT 0,
    "downloadedBytes" INTEGER NOT NULL DEFAULT 0,
    "totalBytes" INTEGER,
    "speedBps" INTEGER,
    "error" TEXT,
    "metadataJson" TEXT NOT NULL DEFAULT '{}',
    "downloadedAt" INTEGER,
    "createdAt" INTEGER NOT NULL,
    "updatedAt" INTEGER NOT NULL,
    "importedFrom" TEXT,
    "legacyRaw" TEXT,
    UNIQUE("subscriptionId", "platformId"),
    FOREIGN KEY ("subscriptionId") REFERENCES "Subscriptions" ("id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "idxMediaSubscriptionStatus" ON "Media" ("subscriptionId", "status");
CREATE INDEX IF NOT EXISTS "idxMediaCreateTime" ON "Media" ("createTime" DESC);
CREATE INDEX IF NOT EXISTS "idxMediaPlatformId" ON "Media" ("platformId");
CREATE INDEX IF NOT EXISTS "idxMediaStatus" ON "Media" ("status");
CREATE INDEX IF NOT EXISTS "idxMediaFilePath" ON "Media" ("filePath");

CREATE TABLE IF NOT EXISTS "DownloadQueue" (
    "id" INTEGER PRIMARY KEY AUTOINCREMENT,
    "subscriptionId" TEXT,
    "mediaId" TEXT,
    "kind" TEXT NOT NULL,
    "targetUrl" TEXT,
    "priority" INTEGER NOT NULL DEFAULT 50,
    "state" TEXT NOT NULL DEFAULT 'queued',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "maxAttempts" INTEGER NOT NULL DEFAULT 3,
    "workerId" TEXT,
    "leaseUntil" INTEGER,
    "progress" REAL NOT NULL DEFAULT 0,
    "downloadedBytes" INTEGER NOT NULL DEFAULT 0,
    "totalBytes" INTEGER,
    "speedBps" INTEGER NOT NULL DEFAULT 0,
    "message" TEXT,
    "error" TEXT,
    "createdAt" INTEGER NOT NULL,
    "startedAt" INTEGER,
    "finishedAt" INTEGER,
    FOREIGN KEY ("subscriptionId") REFERENCES "Subscriptions" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("mediaId") REFERENCES "Media" ("id") ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS "idxQueueStatePriority" ON "DownloadQueue" ("state", "priority" DESC, "id" ASC);
CREATE INDEX IF NOT EXISTS "idxQueueMediaKind" ON "DownloadQueue" ("mediaId", "kind", "state");
CREATE INDEX IF NOT EXISTS "idxQueueSubscriptionKind" ON "DownloadQueue" ("subscriptionId", "kind", "state");

CREATE TABLE IF NOT EXISTS "ImportHistory" (
    "id" INTEGER PRIMARY KEY AUTOINCREMENT,
    "sourcePath" TEXT NOT NULL,
    "sourceKind" TEXT NOT NULL,
    "importedAt" INTEGER NOT NULL,
    "subscriptionsAdded" INTEGER NOT NULL DEFAULT 0,
    "subscriptionsUpdated" INTEGER NOT NULL DEFAULT 0,
    "mediaAdded" INTEGER NOT NULL DEFAULT 0,
    "filesLinked" INTEGER NOT NULL DEFAULT 0,
    "summaryJson" TEXT NOT NULL DEFAULT '{}'
);
"#;

/// v2: import history tracks how many legacy files were adopted (moved/renamed).
pub const MIGRATION_V2: &str = r#"
ALTER TABLE "ImportHistory" ADD COLUMN "filesMoved" INTEGER NOT NULL DEFAULT 0;
"#;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn open_pool(db_path: &Path) -> Result<DbPool> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create database directory {}", parent.display()))?;
    }
    // Switch the database to WAL exactly once before the pool starts opening
    // connections in parallel. Doing it inside every connection's init hook can
    // race with itself ("database is locked") when several connections are
    // created at the same moment.
    {
        let conn = Connection::open(db_path)
            .with_context(|| format!("cannot open SQLite file {}", db_path.display()))?;
        conn.busy_timeout(Duration::from_secs(8))?;
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    }
    let manager = SqliteConnectionManager::file(db_path).with_init(|conn| {
        conn.busy_timeout(Duration::from_secs(8))?;
        conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA busy_timeout = 8000;",
        )?;
        Ok(())
    });
    let pool = r2d2::Pool::builder()
        .max_size(16)
        .min_idle(Some(1))
        .connection_timeout(Duration::from_secs(15))
        .test_on_check_out(true)
        .build(manager)
        .context("cannot open SQLite connection pool")?;
    Ok(pool)
}

pub fn init_schema(conn: &mut Connection) -> Result<()> {
    let current: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V1)?;
        tx.execute(
            "INSERT OR IGNORE INTO \"SchemaMigrations\" (\"version\", \"appliedAt\", \"description\") VALUES (1, ?1, 'initial schema')",
            [now()],
        )?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    let current: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V2)?;
        tx.execute(
            "INSERT OR IGNORE INTO \"SchemaMigrations\" (\"version\", \"appliedAt\", \"description\") VALUES (2, ?1, 'import history filesMoved')",
            [now()],
        )?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
    }
    Ok(())
}

/// Inspect a foreign SQLite database without modifying it.
pub fn inspect_sqlite_readonly(path: &Path) -> Result<Vec<(String, Vec<String>)>> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("cannot open SQLite file {}", path.display()))?;
    let _ = conn.busy_timeout(Duration::from_secs(3));
    list_tables(&conn)
}

pub fn list_tables(conn: &Connection) -> Result<Vec<(String, Vec<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(|r| r.ok())
        .collect();
    let mut out = Vec::new();
    for name in names {
        let cols = table_columns(conn, &name)?;
        out.push((name, cols));
    }
    Ok(out)
}

pub fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let sql = format!("PRAGMA table_info({})", quote_ident(table));
    let mut stmt = conn.prepare(&sql)?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(cols)
}

/// Safe SQLite identifier quoting for dynamic legacy queries.
pub fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_initializes_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let pool = open_pool(&path).unwrap();
        {
            let mut conn = pool.get().unwrap();
            init_schema(&mut conn).unwrap();
            init_schema(&mut conn).unwrap();
            let tables = list_tables(&conn).unwrap();
            let names: Vec<String> = tables.into_iter().map(|(n, _)| n).collect();
            assert!(names.contains(&"Subscriptions".to_string()));
            assert!(names.contains(&"Media".to_string()));
            assert!(names.contains(&"DownloadQueue".to_string()));
            let subs_cols = table_columns(&conn, "Subscriptions").unwrap();
            assert!(subs_cols.contains(&"earliestMediaReached".to_string()));
            assert!(subs_cols.contains(&"fullyDownloaded".to_string()));
        }
    }

    #[test]
    fn quote_ident_escapes_quotes() {
        assert_eq!(quote_ident("weird\"name"), "\"weird\"\"name\"");
    }
}
