//! End-to-end importer/exporter tests against a synthetic 4K Tokkit-style
//! database whose table and column names intentionally differ from TikLoad's
//! canonical schema.

use rusqlite::{Connection, params};
use std::path::Path;
use tokload_core::import;
use tokload_core::{
    AppPaths, Engine, ImportOptions, ImportSourceKind, MediaQuery, SubscriptionKind,
};

fn create_legacy_dir(root: &Path) -> std::path::PathBuf {
    let legacy = root.join("4K Tokkit");
    std::fs::create_dir_all(legacy.join("@tiktok")).unwrap();
    std::fs::create_dir_all(legacy.join("#funny")).unwrap();
    std::fs::create_dir_all(legacy.join("sound_6956990112127585029")).unwrap();

    // Dummy downloaded files. Names carry TikTok ids like real 4K Tokkit files.
    std::fs::write(
        legacy.join("@tiktok/2026-12-10_clip_7717801318034787615.mp4"),
        vec![7u8; 4096],
    )
    .unwrap();
    std::fs::write(
        legacy.join("#funny/2026-11-01_old_1234567890123456789.mp4"),
        vec![3u8; 2048],
    )
    .unwrap();
    std::fs::write(
        legacy.join("sound_6956990112127585029/2026-10-01_sound_7000000000000000001.mp4"),
        vec![1u8; 1024],
    )
    .unwrap();

    let db = legacy.join("tokkit.sqlite");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        r#"
        CREATE TABLE Subscriptions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            type TEXT,
            name TEXT,
            title TEXT,
            url TEXT,
            folderName TEXT,
            avatarUrl TEXT,
            isPinned INTEGER,
            updateTime TEXT,
            created INTEGER,
            earliestMediaReached INTEGER,
            fullyDownloaded INTEGER,
            downloadWithoutInterruptions INTEGER
        );
        CREATE TABLE LegacyPosts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            subId INTEGER,
            awemeId TEXT,
            caption TEXT,
            webUrl TEXT,
            file TEXT,
            author TEXT,
            createTime INTEGER,
            status TEXT
        );
        CREATE TABLE AppPreferences (key TEXT, value TEXT);
        INSERT INTO AppPreferences VALUES ('theme', 'dark');
        "#,
    )
    .unwrap();
    conn.execute(
        "INSERT INTO Subscriptions (type,name,title,url,folderName,avatarUrl,isPinned,updateTime,created,earliestMediaReached,fullyDownloaded,downloadWithoutInterruptions)
         VALUES ('user','tiktok','TikTok','https://www.tiktok.com/@tiktok','@tiktok','https://example.com/a.jpg',1,'2026-12-01 10:00:00',1700000000,1600000000,1,1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO Subscriptions (type,name,title,url,folderName,isPinned,created,fullyDownloaded)
         VALUES ('hashtag','funny','#funny','https://www.tiktok.com/tag/funny','#funny',0,1700000100,0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO Subscriptions (type,name,url,folderName,created)
         VALUES ('sound','Build-a-Btch-6956990112127585029','https://www.tiktok.com/music/Build-a-Btch-6956990112127585029','sound_6956990112127585029',1700000200)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO Subscriptions (type,name,url,created)
         VALUES ('liked','mylikes','https://www.tiktok.com/@mylikes/liked',1700000300)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO LegacyPosts (subId,awemeId,caption,webUrl,file,author,createTime,status)
         VALUES (1,'7717801318034787615','Imported caption','https://www.tiktok.com/@tiktok/video/7717801318034787615','@tiktok/2026-12-10_clip_7717801318034787615.mp4','tiktok',1765360800,'done')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO LegacyPosts (subId,awemeId,caption,webUrl,author,createTime,status)
         VALUES (2,'1234567890123456789','Funny old clip','https://www.tiktok.com/@someone/video/1234567890123456789','someone',1761900000,'done')",
        [],
    )
    .unwrap();
    db
}

fn data_paths(root: &Path) -> AppPaths {
    AppPaths::with_output(root.join("data"), root.join("out"))
}

#[tokio::test]
async fn imports_legacy_sqlite_indexes_files_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_db = create_legacy_dir(dir.path());
    let legacy_dir = legacy_db.parent().unwrap().to_path_buf();

    // Inspect without touching anything.
    let preview = import::inspect_file(&legacy_db).unwrap();
    assert_eq!(preview.source_kind, ImportSourceKind::TokkitSqlite);
    assert_eq!(preview.subscriptions_found, 4);
    assert!(preview.can_import);
    let subs_table = preview
        .tables
        .iter()
        .find(|t| t.role == "subscriptions")
        .expect("subscriptions table detected");
    assert_eq!(subs_table.name, "Subscriptions");
    let media_table = preview
        .tables
        .iter()
        .find(|t| t.role == "media")
        .expect("media table detected");
    assert_eq!(media_table.name, "LegacyPosts");

    let engine = Engine::open_quiet(data_paths(dir.path())).await.unwrap();
    let options = ImportOptions {
        import_subscriptions: true,
        import_media: true,
        link_existing_files: true,
        adopt_files: false,
        source_dir: Some(legacy_dir.clone()),
        queue_sync: false,
    };
    let summary = engine
        .import_file(legacy_db.clone(), options.clone())
        .await
        .unwrap();
    assert_eq!(summary.subscriptions_added, 4);
    assert_eq!(summary.subscriptions_updated, 0);
    assert!(
        summary.media_added >= 3,
        "media_added = {}",
        summary.media_added
    );
    assert!(
        summary.files_linked >= 2,
        "files_linked = {}",
        summary.files_linked
    );

    {
        let conn = engine.pool.get().unwrap();
        let views = tokload_core::store::list_subscriptions(&conn, None, true).unwrap();
        assert_eq!(views.len(), 4);
        let tiktok = views
            .iter()
            .find(|v| v.subscription.name == "tiktok")
            .unwrap();
        assert_eq!(tiktok.subscription.kind, SubscriptionKind::User);
        assert!(tiktok.subscription.pinned);
        assert!(tiktok.subscription.download_without_interruptions);
        assert_eq!(tiktok.done, 1, "legacy media row links to its file");
        assert!(tiktok.subscription.legacy_raw.is_some());

        let funny = views
            .iter()
            .find(|v| v.subscription.kind == SubscriptionKind::Hashtag)
            .unwrap();
        assert_eq!(funny.subscription.name, "funny");
        assert_eq!(funny.subscription.folder_name, "#funny");
        // The media row had no file path, but the folder scan found its file.
        assert_eq!(funny.done, 1, "hashtag media linked from folder scan");

        let sound = views
            .iter()
            .find(|v| v.subscription.kind == SubscriptionKind::Sound)
            .unwrap();
        assert_eq!(sound.subscription.name, "6956990112127585029");
        assert_eq!(sound.done, 1, "files from a sound folder were indexed");

        let liked = views
            .iter()
            .find(|v| v.subscription.kind == SubscriptionKind::Liked)
            .unwrap();
        assert_eq!(liked.subscription.name, "mylikes");
        // Liked/saved collections are supported now; they require a logged-in
        // TikTok account when the sync job actually runs.
        assert!(
            engine
                .sync_subscription(&liked.subscription.id, false)
                .is_ok()
        );
    }

    // Re-importing the same database updates instead of duplicating.
    let summary2 = engine
        .import_file(legacy_db.clone(), options.clone())
        .await
        .unwrap();
    assert_eq!(summary2.subscriptions_added, 0);
    assert_eq!(summary2.subscriptions_updated, 4);
    {
        let conn = engine.pool.get().unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM \"Subscriptions\"", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 4);
        let history = tokload_core::store::list_import_history(&conn, 10).unwrap();
        assert_eq!(history.len(), 2);
    }

    // Legacy folder scan must not create duplicates when a media row already exists.
    let conn = engine.pool.get().unwrap();
    let media = tokload_core::store::list_media(
        &conn,
        &MediaQuery {
            limit: 100,
            ..Default::default()
        },
    )
    .unwrap();
    let clip = media
        .iter()
        .find(|m| m.platform_id == "7717801318034787615")
        .unwrap();
    assert!(
        clip.file_path
            .as_ref()
            .unwrap()
            .ends_with("2026-12-10_clip_7717801318034787615.mp4")
    );
    assert!(clip.exists_on_disk());
    assert_eq!(clip.status, tokload_core::MediaStatus::Done);
}

#[tokio::test]
async fn export_roundtrip_json_csv_and_backup() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_db = create_legacy_dir(dir.path());
    let legacy_dir = legacy_db.parent().unwrap().to_path_buf();
    let source = Engine::open_quiet(data_paths(dir.path())).await.unwrap();
    let summary = source
        .import_file(
            legacy_db,
            ImportOptions {
                source_dir: Some(legacy_dir),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(summary.subscriptions_added, 4);

    let conn = source.pool.get().unwrap();
    let json_path = dir.path().join("exports/subscriptions.json");
    let json_summary = import::export_subscriptions_json(&conn, &json_path).unwrap();
    assert_eq!(json_summary.subscriptions, 4);
    let preview = import::inspect_file(&json_path).unwrap();
    assert_eq!(preview.source_kind, ImportSourceKind::TikLoadJson);
    assert_eq!(preview.subscriptions_found, 4);

    let csv_path = dir.path().join("exports/subscriptions.csv");
    assert_eq!(
        import::export_subscriptions_csv(&conn, &csv_path)
            .unwrap()
            .subscriptions,
        4
    );
    let library_csv = dir.path().join("exports/library.csv");
    assert!(
        import::export_library_csv(&conn, &library_csv, None)
            .unwrap()
            .media
            >= 3
    );
    let backup_path = dir.path().join("exports/backup.sqlite");
    let backup = import::export_backup(&conn, &backup_path).unwrap();
    assert_eq!(backup.subscriptions, 4);
    drop(conn);

    // JSON roundtrip into a fresh data directory.
    let target = Engine::open_quiet(data_paths(&dir.path().join("target-json")))
        .await
        .unwrap();
    let opts = ImportOptions {
        link_existing_files: false,
        ..Default::default()
    };
    let json_import = target.import_file(json_path, opts.clone()).await.unwrap();
    assert_eq!(json_import.source_kind, ImportSourceKind::TikLoadJson);
    assert_eq!(json_import.subscriptions_added, 4);
    {
        let conn = target.pool.get().unwrap();
        let views = tokload_core::store::list_subscriptions(&conn, None, true).unwrap();
        let sound = views
            .iter()
            .find(|v| v.subscription.kind == SubscriptionKind::Sound)
            .unwrap();
        assert_eq!(sound.subscription.name, "6956990112127585029");
        let funny = views
            .iter()
            .find(|v| v.subscription.kind == SubscriptionKind::Hashtag)
            .unwrap();
        assert!(funny.subscription.title.contains("funny"));
    }

    // CSV roundtrip.
    let target_csv = Engine::open_quiet(data_paths(&dir.path().join("target-csv")))
        .await
        .unwrap();
    let csv_import = target_csv
        .import_file(csv_path, opts.clone())
        .await
        .unwrap();
    assert_eq!(csv_import.subscriptions_added, 4);

    // SQLite backup roundtrip (TikLoad backup detected as such).
    let target_backup = Engine::open_quiet(data_paths(&dir.path().join("target-backup")))
        .await
        .unwrap();
    let backup_import = target_backup.import_file(backup_path, opts).await.unwrap();
    assert_eq!(backup_import.source_kind, ImportSourceKind::TikLoadBackup);
    assert_eq!(backup_import.subscriptions_added, 4);
    assert!(backup_import.media_added >= 3);
}

#[tokio::test]
async fn imports_flexible_tokkit_json_export() {
    let dir = tempfile::tempdir().unwrap();
    let export = dir.path().join("subscriptions_export.json");
    std::fs::write(
        &export,
        serde_json::json!({
            "subscriptions": [
                {"subscriptionType": "hashtag", "subscriptionName": "cats", "link": "https://www.tiktok.com/tag/cats", "folderName": "#cats", "options": {"pinned": true}},
                "https://www.tiktok.com/@someone/video/7717801318034787615",
                {"type": "sound", "name": "Build-a-Btch-6956990112127585029", "url": "https://www.tiktok.com/music/Build-a-Btch-6956990112127585029"},
                {"type": "2", "name": "@numeric_kind", "url": "https://www.tiktok.com/@numeric_kind"},
                {"type": "profile", "name": "#oops_tags", "url": "https://www.tiktok.com/tag/oops_tags"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let preview = import::inspect_file(&export).unwrap();
    assert_eq!(preview.source_kind, ImportSourceKind::TokkitJson);
    assert_eq!(preview.subscriptions_found, 5);

    let engine = Engine::open_quiet(data_paths(dir.path())).await.unwrap();
    let summary = engine
        .import_file(
            export,
            ImportOptions {
                link_existing_files: false,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(summary.subscriptions_added, 5);
    let conn = engine.pool.get().unwrap();
    let views = tokload_core::store::list_subscriptions(&conn, None, true).unwrap();
    let by_name = |name: &str| views.iter().find(|v| v.subscription.name == name).unwrap();
    assert_eq!(by_name("cats").subscription.kind, SubscriptionKind::Hashtag);
    assert!(by_name("cats").subscription.pinned);
    assert_eq!(
        by_name("7717801318034787615").subscription.kind,
        SubscriptionKind::Video
    );
    assert_eq!(
        by_name("6956990112127585029").subscription.kind,
        SubscriptionKind::Sound
    );
    // Numeric type with a plain @name and /@ URL heuristically resolves to a user.
    assert_eq!(
        by_name("numeric_kind").subscription.kind,
        SubscriptionKind::User
    );
    // # prefix + /tag/ URL wins over the textual kind.
    assert_eq!(
        by_name("oops_tags").subscription.kind,
        SubscriptionKind::Hashtag
    );
}

#[test]
fn missing_or_broken_files_are_reported_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.sqlite");
    std::fs::write(&bad, b"not a database").unwrap();
    let err = import::inspect_file(&dir.path().join("missing.json")).unwrap_err();
    assert!(format!("{err:#}").contains("не найден") || format!("{err:#}").contains("Не найден"));
    // Unknown extension with unknown content is flagged, not panicked on.
    let unknown = dir.path().join("random.bin");
    std::fs::write(&unknown, b"\x00\x01\x02\x03").unwrap();
    let preview = import::inspect_file(&unknown).unwrap();
    assert_eq!(preview.source_kind, ImportSourceKind::Unknown);
    let _ = params![1];
}

#[tokio::test]
async fn reimport_with_moved_external_storage_repairs_missing_file_links() {
    // Simulates an external disk whose folder/mount point changed after the
    // first import. Existing library files must stay untouched; missing links
    // are repaired from the newly selected folder on re-import.
    let dir = tempfile::tempdir().unwrap();
    let legacy_db = create_legacy_dir(dir.path());
    let legacy_old = legacy_db.parent().unwrap().to_path_buf();
    let engine = Engine::open_quiet(data_paths(dir.path())).await.unwrap();
    let summary = engine
        .import_file(
            legacy_db.clone(),
            ImportOptions {
                source_dir: Some(legacy_old.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(summary.subscriptions_added, 4);

    // Create a local TikLoad-downloaded file for an unrelated item to ensure it is not touched.
    let local_file = dir
        .path()
        .join("out")
        .join("@tiktok")
        .join("local_9999999999999999999.mp4");
    std::fs::create_dir_all(local_file.parent().unwrap()).unwrap();
    std::fs::write(&local_file, vec![9u8; 512]).unwrap();
    {
        let conn = engine.pool.get().unwrap();
        let views = tokload_core::store::list_subscriptions(&conn, None, true).unwrap();
        let tiktok = views
            .iter()
            .find(|v| v.subscription.name == "tiktok")
            .unwrap();
        let inserted = tokload_core::store::insert_media_legacy(
            &conn,
            &tiktok.subscription.id,
            "9999999999999999999",
            "https://www.tiktok.com/@tiktok/video/9999999999999999999",
            "Local file already downloaded by TikLoad",
            Some("tiktok"),
            Some(&local_file.to_string_lossy()),
            tokload_core::MediaStatus::Done,
            Some(1_700_000_000),
            Some("local"),
            None,
        )
        .unwrap()
        .unwrap();
        assert!(inserted.exists_on_disk());
    }

    // "Move" the external storage folders (videos) to a new mount point while
    // the small database stays where it was (a typical external-disk setup).
    let legacy_new = dir.path().join("ExternalDriveNew").join("4K Tokkit");
    std::fs::create_dir_all(&legacy_new).unwrap();
    for folder in ["@tiktok", "#funny", "sound_6956990112127585029"] {
        std::fs::rename(legacy_old.join(folder), legacy_new.join(folder)).unwrap();
        assert!(!legacy_old.join(folder).exists());
    }

    // A plain inspect/re-import must show broken links until the new folder is supplied.
    let reimport = engine
        .import_file(
            legacy_db.clone(),
            ImportOptions {
                source_dir: Some(legacy_new.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("reimport failed: {e:#}"));
    assert_eq!(reimport.subscriptions_added, 0);
    assert_eq!(reimport.subscriptions_updated, 4);
    assert!(
        reimport.files_linked >= 2,
        "files_linked = {}",
        reimport.files_linked
    );

    let conn = engine.pool.get().unwrap();
    let media = tokload_core::store::list_media(
        &conn,
        &tokload_core::MediaQuery {
            limit: 100,
            ..Default::default()
        },
    )
    .unwrap();
    // Legacy files now point into the new storage path and exist on disk.
    let clip = media
        .iter()
        .find(|m| m.platform_id == "7717801318034787615")
        .unwrap();
    let clip_path = clip.file_path.as_deref().unwrap();
    assert!(
        clip_path.contains("ExternalDriveNew"),
        "path was not repaired: {clip_path}"
    );
    assert!(clip.exists_on_disk());
    let funny = media
        .iter()
        .find(|m| m.platform_id == "1234567890123456789")
        .unwrap();
    assert!(funny.exists_on_disk());
    assert!(
        funny
            .file_path
            .as_deref()
            .unwrap()
            .contains("ExternalDriveNew")
    );
    // The user's own TikLoad download stays at its original place.
    let local = media
        .iter()
        .find(|m| m.platform_id == "9999999999999999999")
        .unwrap();
    assert_eq!(
        local.file_path.as_deref(),
        Some(local_file.to_string_lossy().as_ref())
    );
    assert!(local_file.is_file());
    // No duplicate rows were created.
    assert_eq!(media.len(), 4);
}

#[tokio::test]
async fn adopt_option_moves_and_renames_legacy_files_into_output_dir() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_db = create_legacy_dir(dir.path());
    let legacy_dir = legacy_db.parent().unwrap().to_path_buf();
    let engine = Engine::open_quiet(data_paths(dir.path())).await.unwrap();
    let output_dir = std::fs::canonicalize(data_paths(dir.path()).default_output_dir).unwrap();

    let summary = engine
        .import_file(
            legacy_db.clone(),
            ImportOptions {
                adopt_files: true,
                source_dir: Some(legacy_dir.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(summary.subscriptions_added, 4);
    assert_eq!(summary.files_failed, 0, "warnings: {:?}", summary.warnings);
    assert_eq!(
        summary.files_moved, 3,
        "all linked legacy media files are adopted: {:?}",
        summary.warnings
    );

    // Legacy media files are gone from the old storage, the database is untouched.
    assert!(legacy_db.is_file());
    assert!(
        !legacy_dir
            .join("@tiktok/2026-12-10_clip_7717801318034787615.mp4")
            .exists()
    );
    assert!(
        !legacy_dir.join("@tiktok").exists(),
        "empty legacy folder is pruned"
    );
    assert!(
        !legacy_dir
            .join("#funny/2026-11-01_old_1234567890123456789.mp4")
            .exists()
    );
    assert!(!legacy_dir.join("#funny").exists());

    let conn = engine.pool.get().unwrap();
    let media = tokload_core::store::list_media(
        &conn,
        &tokload_core::MediaQuery {
            limit: 100,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(media.len(), 3);
    for item in &media {
        let path = Path::new(item.file_path.as_deref().unwrap());
        assert!(
            path.starts_with(&output_dir),
            "file is inside TikLoad output dir: {}",
            path.display()
        );
        assert!(
            item.exists_on_disk(),
            "file exists at new path: {}",
            path.display()
        );
        assert_eq!(item.status, tokload_core::MediaStatus::Done);
    }
    let clip = media
        .iter()
        .find(|m| m.platform_id == "7717801318034787615")
        .unwrap();
    let clip_name = Path::new(clip.file_path.as_deref().unwrap())
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        clip_name.ends_with("_Imported_caption_7717801318034787615.mp4"),
        "renamed to TikLoad standard: {clip_name}"
    );
    assert!(clip.file_path.as_deref().unwrap().contains("@tiktok"));

    let funny = media
        .iter()
        .find(|m| m.platform_id == "1234567890123456789")
        .unwrap();
    assert!(funny.file_path.as_deref().unwrap().contains("#funny"));
    let sound = media
        .iter()
        .find(|m| m.platform_id == "7000000000000000001")
        .unwrap();
    assert!(
        sound
            .file_path
            .as_deref()
            .unwrap()
            .contains("sound_6956990112127585029")
    );

    // New downloads for these subscriptions will land next to the adopted files.
    let views = tokload_core::store::list_subscriptions(&conn, None, true).unwrap();
    for v in &views {
        let expected =
            tokload_core::paths::sanitize_folder_name(v.subscription.kind, &v.subscription.name);
        assert_eq!(v.subscription.folder_name, expected);
    }

    // Re-importing is a no-op for files and never creates duplicates.
    let again = engine
        .import_file(
            legacy_db,
            ImportOptions {
                adopt_files: true,
                source_dir: Some(legacy_dir),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(again.files_moved, 0);
    assert_eq!(again.files_failed, 0);
    assert_eq!(again.subscriptions_added, 0);
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM \"Media\"", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 3);
    let history = tokload_core::store::list_import_history(&conn, 10).unwrap();
    assert_eq!(history[0].files_moved, 0);
    assert_eq!(history[1].files_moved, 3);
}
