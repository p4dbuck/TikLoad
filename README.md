# TikLoad

**A native, cross-platform TikTok downloader and personal archive for Windows, macOS, and Linux, written in Rust.**  
A 4K Tokkit alternative: bulk-download accounts, hashtags, sounds, videos, and collections; sign in to TikTok to archive your liked and saved videos; auto-update subscriptions; remove watermarks; import an existing 4K Tokkit database (optionally moving and renaming its files into TikLoad's folder layout); export your data; and use the interface in Russian, English, German, French, or Arabic.

![TikLoad — dark theme](docs/screenshots/dashboard-dark.png)

| Onboarding | Media inspector |
| --- | --- |
| ![Onboarding](docs/screenshots/onboarding-light.png) | ![Media inspector](docs/screenshots/media-inspector.png) |
| **Import from 4K Tokkit** | **Import result** |
| ![Import preview](docs/screenshots/import-preview.png) | ![Import result](docs/screenshots/import-result.png) |
| **Subscription** | **New subscription** |
| ![Subscription](docs/screenshots/subscription-dark.png) | ![New subscription](docs/screenshots/add-subscription-dark.png) |
| **TikTok account** | **Settings and tools** |
| ![TikTok account](docs/screenshots/account-light.png) | ![Settings and tools](docs/screenshots/settings-tools.png) |

All UI screenshots use the English interface.

## Features,


| Area | What TikLoad does |
| --- | --- |
| **Subscriptions** | Accounts (`@handle` or profile URL), hashtags (`#tag`), sounds (music URL), single videos, collections, and your account's liked and saved videos. Quick add from the dashboard, pinning, per-subscription folders, manual refresh. |
| **TikTok account** | Interactive sign-in through a real Chromium-based browser window (Chrome, Chromium, Microsoft Edge, Brave, or Vivaldi) using a persistent TikLoad profile. Passwords are entered only on TikTok. The session is stored locally, can be checked on demand, and powers downloads of liked and saved videos through the regular queue; signing out removes the stored cookies. |
| **Downloads** | Quality presets: maximum, 1080p, 720p, 480p, 360p. Covers, descriptions, subtitles (when available), and optional `info.json`. Skip already-downloaded files. Up to 16 parallel video downloads (default 4). |
| **Batches and pauses** | Like 4K Tokkit: new videos are queued in batches of 1,000 by default; a subscription can be set to "No pauses" or you can click "Download N more" / "Download all". |
| **Auto-update** | Modes: Off, Pinned only, All subscriptions; interval 6/12/24/48/72 hours. Incremental checks for subscriptions that are already complete. |
| **Queue** | Persistent SQLite queue: priorities (manual jobs above auto-updates), pause/resume, cancel queued jobs, retry failed jobs, clear history, live progress and speed, job leases, and crash recovery. |
| **Library** | Cover grid with search, filters (done / active / errors / favorites), sorting, and a media inspector: description, stats, size, resolution, duration, status, open file/folder, copy description, favorites, re-download, and delete. |
| **Watermark removal** | FFmpeg (`delogo`, bottom-right corner). The original stays next to a cleaned copy with the `_nowm.mp4` suffix. Can also run automatically after each download. |
| **4K Tokkit import** | `tokkit.sqlite` / `tokkit.app.sqlite` / `data.sqlite` (SQLite), `.json` and `.csv` subscription exports, and TikLoad backups. Schema auto-detection, column-mapping preview, linking existing files in place, idempotent re-import. The **Move and rename files** option moves videos from the selected 4K Tokkit folder into TikLoad's download folder and normalizes folder/file names to TikLoad's standard. |
| **Export** | Subscriptions to JSON (close to the 4K Tokkit structure) and CSV, library to CSV, and a full SQLite backup (`VACUUM INTO`). |
| **Tools & auto-install** | One-click **Install missing** button in Settings → Tools downloads managed builds of both `yt-dlp` and `FFmpeg` into TikLoad's data directory when they are absent. Individual Install/update buttons and manual binary path fields are also available. `yt-dlp` is additionally auto-installed on first download if needed; project-local tools take precedence over `PATH`. |
| **Network** | HTTP/SOCKS5 proxy, cookies from a browser or a `cookies.txt` file (via `yt-dlp`) for private accounts and restricted content. |
| **Interface** | Light and dark themes, Inter typeface, Phosphor icons, five UI languages (Russian, English, German, French, Arabic), adaptive layout, virtualized subscription list, drag-and-drop import, native OS dialogs, no system tray required. On first launch TikLoad picks the detected OS language when it is supported and otherwise opens in English; the chosen language is saved. Arabic is displayed right-to-left with a bundled Noto Sans Arabic font and a mirrored sidebar. |
| **Scaling** | SQLite WAL + connection pool, transactional job claiming with leases, bounded batches, cursor pagination, async workers, cover loading/decoding off the UI thread, and virtualization for large lists. |

### Screenshots

- `docs/screenshots/` contains real captures produced by the built-in screenshot harness (not mockups).

## Quick start

### Requirements

- **Rust 1.85+** (stable; the project is built and tested with Rust 1.100).
- **Windows 10/11**, **macOS 12+**, or **Ubuntu 22.04+** (or another modern Linux distribution with Vulkan/Wayland/X11).
- `yt-dlp`: installed automatically on first download if missing, or downloaded with **Settings → Tools → Install missing**. You can also point to your own binary in Settings.
- `ffmpeg`: optional for downloads, required for watermark removal. It can be installed with the same **Install missing** button or **Install / update** button in Settings → Tools, or provided manually (`brew install ffmpeg`, `winget install FFmpeg`, `sudo apt install ffmpeg`).
- A Chromium-based browser is required only for interactive TikTok account sign-in. TikLoad does not bundle a browser.

### Build and run

```bash
# from the repository root
cargo run --release -p tokload-desktop
```

Release binary: `target/release/tikload` (`tikload.exe` on Windows).

Platform build notes:

```bash
# macOS (Xcode Command Line Tools required)
cargo build --release -p tokload-desktop

# Windows (MSVC toolchain + Visual Studio Build Tools)
cargo build --release -p tokload-desktop

# Ubuntu 22.04+
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libwayland-dev libxkbcommon-dev libx11-dev \
  libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libvulkan1 mesa-vulkan-drivers
cargo build --release -p tokload-desktop
```

### Tests

```bash
cargo test --workspace

# Live checks against TikTok native extractors (network required):
cargo test -p tokload-core --test live -- --ignored --nocapture

# Optional live check of the FFmpeg auto-installer (~25 MB download):
cargo test -p tokload-core installs_ffmpeg_into_managed_tools -- --ignored --nocapture
```

Import tests use a synthetic 4K Tokkit-like database with different table and column names and cover auto-detection, file linking, file adoption/move/rename, idempotency, JSON/CSV export, and backup. The desktop crate includes localization tests for dictionary completeness, placeholder parity, and Arabic shaping.

## How to use

1. **Add a subscription** from the Overview or Subscriptions screen: paste a TikTok link, `@handle`, or `#hashtag`, then click Download.
   - The first real download may install `yt-dlp` into TikLoad's data directory; progress and completion are shown as toasts.
   - Accounts and sounds are extracted by TikLoad's native extractors (with `yt-dlp` fallback); single videos and collections go through `yt-dlp`.
2. **TikTok account**: open the Account page, enter your handle, and sign in in the browser window that opens. After sign-in, the Liked and Saved cards become available; their Download button creates a subscription and queues its videos. "Check session" verifies the stored session; "Sign out" removes local account cookies.
3. **Follow the queue** on the Queue page: active jobs, speed, pause/resume, cancel queued jobs, retry failures. Jobs are stored in SQLite and survive restarts.
4. **Library**: click a cover to open the inspector. From there you can open the video or its folder, copy the description, toggle favorite, re-download, remove the watermark, or delete the entry (with or without the file).
5. **Auto-update** is configured in Settings → Auto-update. Pinned subscriptions (pin icon) are checked in the background.
6. **Languages and theme** are switched immediately in Settings → Language and theme; the choice is saved in the database. A fresh configuration uses the OS language (macOS preferred locale, Linux `LC_ALL`/`LC_MESSAGES`/`LANG`/`LANGUAGE`, Windows UI language) if it maps to Russian, English, German, French, or Arabic; unknown or unsupported locales default to English.
7. **Import from 4K Tokkit** is described below.

### Auto-installed tools (yt-dlp and FFmpeg)

TikLoad uses two external command-line tools and can install both for you:

- Open **Settings → Tools**. If either `yt-dlp` or `FFmpeg` is missing, a primary **Install missing** button appears at the top of the card. Clicking it downloads and installs every missing tool in parallel.
- Each tool also has its own **Install / update** button, which downloads the latest managed build into `<data dir>/tools/` and verifies that it runs.
- **yt-dlp** is downloaded from the official `yt-dlp/yt-dlp` GitHub releases (`yt-dlp_macos`, `yt-dlp.exe`, `yt-dlp_linux*`). The download worker also installs it automatically when a sync/download needs it and no binary is found.
- **FFmpeg** is downloaded from maintained static-build releases: `eugeneware/ffmpeg-static` for macOS (arm64/x64 `.gz`) and `BtbN/FFmpeg-Builds` for Linux (x64/arm64 `.tar.xz`) and Windows (x64/arm64 `.zip`). Archives are unpacked with the OS-bundled `tar`/`gunzip` (PowerShell `Expand-Archive` as a Windows fallback); no extra system libraries are required.
- If you prefer your own builds, set the paths in Settings or use the `YT_DLP_PATH` / `FFMPEG_PATH` environment variables. Resolution order is: environment variable → explicit Settings path → managed copy in `<data dir>/tools/` → `PATH`.
- Installing FFmpeg requires internet access to GitHub. If you are offline, install FFmpeg manually and point TikLoad to it in Settings.

### Data locations

Standard OS directories (or the `TIKLOAD_HOME` environment variable):

| OS | Data directory |
| --- | --- |
| macOS | `~/Library/Application Support/com.TikLoad.TikLoad` |
| Windows | `%APPDATA%\TikLoad\TikLoad\data` (see `directories::ProjectDirs`) |
| Linux | `~/.local/share/tikload` |

Contents: `tikload.sqlite` (+ WAL), `cache/covers`, `cache/avatars`, `cache/tmp`, `tools/` (managed `yt-dlp` and `ffmpeg`), `backups/`, `browser-profile/` (persistent browser profile for TikTok sign-in), `tiktok-account.json` and `tiktok-account-cookies.txt` (saved TikTok session; created with `0600` permissions on Unix). The exact data path is shown in Settings → Data.

The default download folder is `~/Downloads/TikLoad` (or `TIKLOAD_OUTPUT_DIR`). Folder layout:

```text
TikLoad/
├── @username/
│   └── 2026-12-10_Clip_description_7717801318034787615.mp4
├── #hashtag/
├── sound_6956990112127585029/
└── video_7717801318034787615/
```

## TikTok account: sign-in, liked and saved videos

1. Open **Account**, enter your TikTok handle (`@name` or a profile URL), and click **Sign in to TikTok**.
2. TikLoad launches an installed Chromium-based browser as a normal window (without attaching automation/DevTools domains to the page) with a dedicated persistent profile (`browser-profile/`), clears only stale TikTok login cookies from earlier attempts (keeping anonymous device-trust cookies), and opens TikTok's login page. Sign in normally, including captcha, QR or 2FA if prompted. The window closes automatically once fresh TikTok session cookies appear.
3. TikLoad reads TikTok cookies over the DevTools protocol, stores them privately in `tiktok-account.json`, and writes a Netscape-format `tiktok-account-cookies.txt` for `yt-dlp`. Profile fields (real handle, `secUid`, user ID, nickname, avatar) are filled from TikTok's account-info endpoint and the public profile page on a best-effort basis; a blocked metadata lookup never discards a valid session.
4. The **Liked** and **Saved** cards create pinned subscriptions (`Liked` uses `/api/favorite/item_list/`; `Saved` uses `/api/user/collect/item_list/`) and queue their videos through the normal sync/download pipeline. If TikTok rejects the direct API request, TikLoad retries the request inside a short-lived headless Chromium page with the stored session cookies so TikTok's own scripts can attach signed anti-bot parameters. Downloads use `yt-dlp` with the managed account cookies.
5. **Check session** verifies the session against TikTok's account endpoint and refreshes the stored profile fields and user ID. **Sign out** deletes the local account JSON and managed cookies file; downloaded videos and subscriptions remain.

Cookie precedence for `yt-dlp`: explicit `cookies.txt` from Settings → managed account session → browser cookies selected in Settings.

The sign-in window needs a Chromium-compatible browser. TikLoad searches common install locations and `PATH`; set `TIKLOAD_BROWSER_PATH` to point to a specific executable. On Linux the browser is launched with `--no-sandbox`.

## Importing a 4K Tokkit database

Four source types are supported (choose a file or drop it onto the window):

1. **4K Tokkit SQLite database** — `tokkit.sqlite`, `tokkit.app.sqlite`, `data.sqlite`, or a `.db` / `.backup` file.
2. **4K Tokkit subscriptions export** — `.json` with flexible key matching (`type` / `subscriptionType`, `name` / `subscriptionName` / `username` / `query`, `url` / `link`, `folderName` / `folder`, nested `options` / `settings`). Plain link lines are also accepted.
3. **Legacy CSV export** — `.csv` with or without headers.
4. **TikLoad export/backup** — subscriptions JSON or a full `tikload.sqlite` snapshot.

### How TikLoad recognizes a foreign schema

The proprietary 4K Tokkit schema changes between versions, so the importer (`crates/tokload-core/src/import.rs`) is not tied to one rigid set of columns:

1. Reads `sqlite_master` and `PRAGMA table_info` **read-only**.
2. Scores tables: looks for a subscriptions table (name contains `subscription`, or synonym columns `name` / `url` + `type`) and a media table (name contains `media` / `video` / `post` / `download` / `item` and has `subscriptionId`, `platformId`, `webUrl`, or `filePath`).
3. Maps columns case-insensitively, ignoring `_` and `-`, using synonym dictionaries (`SUB_ALIASES`, `MEDIA_ALIASES`). Examples: `subscriptionType → kind`, `userName/query → name`, `folderName/outputFolder → folder`, `awemeId → platformId`, `caption → description`, `file → filePath`.
4. Normalizes the subscription type: textual values (`user`, `hashtag`, `sound`, `liked`, …) and URL/name/folder heuristics for numeric codes (`/tag/`, `/music/`, `/video/`, `#`, `sound_`, `favorites`, …).
5. Preserves the **complete original row** for each subscription in `legacyRaw` (and for media in `Media.legacyRaw`) and the original id in `legacyId`, so data can be remapped later without re-reading the old file.
6. Resolves canonical name, URL, folder, title, and flags (`pinned`, `autoUpdate`, `downloadWithoutInterruptions`, `includeFeed/Liked/Favorites`), `earliestMediaReached`, `fullyDownloaded`, and last update time.
7. Merges subscriptions by **type + case-insensitive name**: new ones are added, existing ones are updated without losing local folders and download history. Re-importing does not create duplicates.
8. Moves media rows into `Media`: resolves `platformId` (19-digit TikTok ID), description, author, timestamp, and file. If an old database path is relative or from another computer, it is resolved relative to the database folder or the selected 4K Tokkit folder; both slash styles are supported.
9. **Link existing files** (default): TikLoad indexes the 4K Tokkit folder (by default, the database's parent folder) and links files to media by TikTok ID in the filename. For subscriptions whose media table was not recognized, folders named after `folderName` are indexed as well, so files appear in the library immediately. By default files are **not copied or moved**; the library references them at their original paths.
10. **Move and rename files** (optional toggle, available only together with file linking): TikLoad moves into its own download folder (`output_dir`) only media whose paths lie inside the selected 4K Tokkit folder. Each file gets a canonical subscription folder (`@username`, `#hashtag`, `sound_<id>`, `video_<id>`, etc.) and a name like `<date>_<description>_<TikTok ID>.<ext>`; collisions get a `_2`, `_3`, … suffix. The subscription's folder name is updated to the canonical one, and emptied legacy directories are removed. Moves use rename within a disk; across filesystems TikLoad copies to a temporary file and then removes the source. TikLoad's own downloads and files outside the selected 4K Tokkit folder are never touched. The result card reports moved files, and import history stores `filesMoved`.
11. **Storage relocation**: if a video folder moved (for example, an external drive got a new drive letter or mount point), re-run the import and choose the new folder. Missing file paths are relinked to the new locations; existing available files (including TikLoad's own downloads) are not changed.
12. Optionally queues imported subscriptions for updating right after import.

Before importing, the UI shows a preview: detected tables, roles, row counts, mapped columns (`field ← Column`), and warnings. Import options: subscriptions, media, link existing files, move/rename files, 4K Tokkit files folder, destination folder (TikLoad's download folder), and update after import. Import history is stored in `ImportHistory`.

### Compatibility with the 4K Tokkit structure

TikLoad's canonical tables follow 4K Tokkit naming and include key fields used by the app and community (for example SQL edits such as `UPDATE Subscriptions SET earliestMediaReached = NULL, fullyDownloaded = NULL`):

```sql
CREATE TABLE "Subscriptions" (
  "id" TEXT PRIMARY KEY, "type" TEXT, "name" TEXT, "title" TEXT, "url" TEXT,
  "folderName" TEXT, "avatarUrl" TEXT, "externalId" TEXT, "pinned" INTEGER,
  "autoUpdate" INTEGER, "downloadWithoutInterruptions" INTEGER,
  "includeFeed" INTEGER, "includeLiked" INTEGER, "includeFavorites" INTEGER,
  "earliestMediaReached" INTEGER, "fullyDownloaded" INTEGER,
  "lastMediaId" TEXT, "lastCheckedAt" INTEGER, "lastJobAt" INTEGER, "lastError" TEXT,
  "metadataJson" TEXT, "createdAt" INTEGER, "updatedAt" INTEGER,
  "source" TEXT, "legacyId" TEXT, "legacyRaw" TEXT
);
-- plus Media, DownloadQueue, ImportHistory, Settings, SchemaMigrations
```

TikLoad **never writes** to a 4K Tokkit database and does not promise that 4K Tokkit can open a TikLoad database: import is one-way (preserving original rows), while JSON/CSV subscription exports can be moved between applications.

### Import limitations

- The 4K Tokkit schema is closed; heuristics cover reasonable naming variants, but new or unknown columns may not be recognized. The preview shows what was mapped; synonyms can be extended in `import.rs` and covered by tests.
- Numeric subscription type codes without a URL or folder may be classified incorrectly (for example, `liked` → `user`). The original row is saved in `legacyRaw`.
- If the media table is missing or unrecognized, subscriptions are imported and files in subscription folders are indexed; descriptions for those files come from filenames, and full metadata is filled in on refresh.
- Service tables (settings, cache, logs) are not imported.
- Moving files affects only media inside the selected 4K Tokkit folder. Files not linked to media, or outside that folder, stay where they are. If there is not enough free space between filesystems for a temporary copy, that file's move fails and is counted in `filesFailed`; the source remains in place.

## Architecture and scaling

```text
crates/
├── tokload-core/                 # UI-free library
│   ├── models.rs                # domain models and settings
│   ├── db.rs                    # SQLite WAL, r2d2 pool, migrations
│   ├── store.rs                 # repository: subscriptions, media, queue, stats
│   ├── target.rs                # link/@handle/#hashtag parsing
│   ├── extract/                 # native TikTok APIs + yt-dlp (listing and installers)
│   ├── downloader.rs            # yt-dlp download, progress, covers, metadata
│   ├── watermark.rs             # FFmpeg delogo
│   ├── import.rs                # adaptive 4K Tokkit import, file adoption, export, backups
│   ├── account.rs               # TikTok sign-in via Chromium, cookies and session
│   ├── engine.rs                # workers, sync, scheduler, events
│   └── browser.rs               # extension point for hashtag extraction
├── tokload-desktop/              # native app (eframe/egui + wgpu)
│   ├── theme.rs                 # palettes, Inter, Phosphor, Noto Sans Arabic
│   ├── i18n.rs                  # localization (ru/en/de/fr/ar), plurals, Arabic shaping
│   ├── locales/                 # embedded TSV dictionaries (en/de/fr/ar)
│   ├── widgets.rs               # buttons, fields, toggles, progress, covers
│   ├── thumbs.rs                # async cover download/decoding
│   ├── pages/                   # overview, subscriptions, library, queue, account, import, settings
│   ├── modals.rs                # add dialog, media inspector, confirmations
│   └── dev.rs                   # screenshot/QA harness (env variables)
└── .github/workflows/           # CI and release builds for three OSes
```

### Queue and workers

- The queue is the `DownloadQueue` table. Claiming a job does a fast read-only pre-check (`EXISTS ... state = 'queued'`), then an explicit `BEGIN IMMEDIATE` transaction that picks the best job (`ORDER BY priority DESC, id ASC`), marks it `running`, issues a lease, and only then commits. SQLite allows only one writer, so two workers cannot claim the same row; idle workers do not open write transactions and do not disturb real jobs. (An earlier `UPDATE ... RETURNING` version could double-claim in a live smoke test; this is now covered by a multi-threaded regression test with separate pool connections.)
- Jobs: `sync` (fetch/refresh a subscription's list), `download` (download a video), `watermark`, and `refresh_meta`.
- Leases: a worker holds `leaseUntil` and extends it with a heartbeat task. At startup `recover_running_jobs` returns jobs left in `running` by a previous process to the queue, and the scheduler periodically recovers jobs with expired leases (`recover_expired_leases`).
- Up to 16 worker jobs wait on a semaphore; `Settings.concurrent_workers` (1–16) changes the number of simultaneous downloads at runtime (a watch channel swaps the semaphore, and waiting jobs switch to the new one).
- Retries: up to `max_retries` attempts; permanent failures (private account, unsupported link, missing FFmpeg) are not retried.
- Manual jobs have priority 100 (sync) / 90–95 (download); auto-update uses 10/45.
- Events (`EngineEvent`) are broadcast to the UI: `Changed`, `Toast`, `JobProgress`. The UI is woken by a separate task and reloads the data snapshot only on change events, applying progress updates selectively.

### SQLite and concurrency

- WAL, `busy_timeout=8000`, `synchronous=NORMAL`, `foreign_keys=ON`.
- r2d2 pool with up to 16 connections; WAL is enabled once before the pool is created to avoid `database is locked` races when connections initialize in parallel.
- Indexes: `(subscriptionId, status)`, `createTime DESC`, `platformId`, `state, priority DESC, id`; uniqueness links are partially enforced through `UNIQUE(subscriptionId, platformId)`.
- Import and export run in `spawn_blocking`, so the UI thread and workers stay responsive.
- The schema allows multiple worker consumers; the desktop build runs one application instance per data directory.

### Native extractors

- **Accounts**: `creator/item_list` web endpoint with cursor pagination; resolves `secUid` / author id from the public profile page first. Falls back to `yt-dlp` on error.
- **Sounds**: mobile `music/aweme` (`api16-normal-cuseast1a` / `alisg`) with cursor, stats, covers, and metadata; falls back to `yt-dlp`.
- **Hashtags**: public embed page `tiktok.com/embed/tag/<tag>` (latest 10 videos); see limitations.
- **Single videos and collections**: `yt-dlp --flat-playlist --dump-single-json`.
- **Liked and saved account videos**: native web endpoints `api/favorite/item_list/` and `api/user/collect/item_list/` using the stored account session cookies.
- **Downloads**: `yt-dlp` with `--progress-template` (machine-readable progress), `--write-info-json`, covers/subtitles, quality cap `best[height<=N]/best`, proxy, and cookies. After download, metadata is normalized into `Media`, `info.json` is removed unless saving is enabled, and the cover is cached.

### Interface scaling

- The subscription list is virtualized (`ScrollArea::show_rows`): thousands of rows do not create thousands of widgets.
- Covers are downloaded and decoded in Tokio tasks and delivered to the UI as ready `ColorImage` values; caches are kept on disk and in memory. Cover errors never affect video downloads.
- Worker events do not trigger a full page reload on every progress percent.
- Narrow windows stack the two-column Import page and use wrapped toolbars with isolated search fields so buttons, chips, and translated labels do not collide or truncate.

## Settings and environment

| Variable | Purpose |
| --- | --- |
| `TIKLOAD_HOME` | Data directory (portable/headless mode, tests). |
| `TIKLOAD_OUTPUT_DIR` | Default download folder on first launch. |
| `YT_DLP_PATH`, `FFMPEG_PATH` | Explicit binary paths (take precedence over Settings and `PATH`). |
| `TIKLOAD_BROWSER_PATH` | Explicit path to Chrome/Chromium/Edge/Brave for the TikTok sign-in window. |
| `RUST_LOG` | Log level (`info`, `tokload_core=debug`, …). |

QA harness variables (see `crates/tokload-desktop/src/dev.rs`): `TIKLOAD_SCREENSHOT`, `TIKLOAD_UI_PAGE` (`dashboard`, `subscriptions`, `library`, `queue`, `account`, `import`, `settings`), `TIKLOAD_UI_LANG` (`ru`/`en`/`de`/`fr`/`ar`), `TIKLOAD_UI_DETAIL`, `TIKLOAD_UI_MODAL`, `TIKLOAD_UI_THEME`, `TIKLOAD_UI_SIZE`, `TIKLOAD_UI_IMPORT_FILE`, `TIKLOAD_UI_ADOPT`, `TIKLOAD_UI_DO_IMPORT`, `TIKLOAD_UI_INSTALL_TOOLS`, `TIKLOAD_UI_EXIT`. Example:

```bash
TIKLOAD_HOME=/tmp/tikload-ui TIKLOAD_UI_PAGE=library TIKLOAD_UI_LANG=en \
  TIKLOAD_SCREENSHOT=/tmp/tikload.png TIKLOAD_UI_EXIT=1 \
  cargo run -p tokload-desktop
```

## Limitations and honest notes

- **Hashtags**: TikTok signs hashtag feed requests with anti-bot tokens (`X-Gnarly`, `X-Dynosaur`, signed `msToken`) and shows a captcha to automated Chromium (verified: headless Chrome receives “Drag the slider to fit the puzzle”). The public embed page returns only the latest 10 videos without pagination. A new hashtag subscription therefore saves those 10 videos and picks up new ones on refresh; a full deep hashtag feed would require an external signed provider or Chrome with an existing profile, for which `browser.rs` remains as an extension point.
- **TikTok account, liked and saved videos**: sign-in opens a visible installed Chromium browser (Chrome, Chromium, Microsoft Edge, Brave, or Vivaldi). There is no embedded browser, and on Linux the window runs with `--no-sandbox`. The password is entered only on TikTok's site; TikLoad stores the resulting cookies locally. Liked and saved lists are requested from TikTok's native web endpoints (`favorite/item_list` and `user/collect/item_list`) with those cookies, and downloads go through `yt-dlp` with the managed `cookies.txt`. The development environment had no real TikTok account, so the full live chain “browser sign-in → liked/saved listing → download” has not been exercised end-to-end. Private TikTok endpoints may change; if they do, update `extract/native.rs` or use `cookies.txt` in Settings. TikTok Trends remain unavailable as a new subscription type (imported subscriptions of that type are preserved).
- **Automatic tool installation**: managed `yt-dlp` and `FFmpeg` downloads require internet access to GitHub and, for FFmpeg extraction, the OS-bundled `tar`/`gunzip` (or PowerShell on Windows). Offline users can install binaries manually and set paths in Settings or environment variables. A Chromium browser for account sign-in is not auto-installed.
- **Interface languages**: Russian, English, German, French, and Arabic cover all screens, dialogs, and hints. Arabic is rendered with a bundled Arabic shaper and Noto Sans Arabic; the sidebar and navigation are mirrored, but page internals remain LTR, and some mixed Latin/Arabic strings (for example, file paths or technical messages) stay in LTR order. Error messages coming from the core are localized through a known dictionary; unknown technical texts and paths are shown as-is.
- **Avatars**: TikLoad downloads and caches public profile avatars for display; separate avatar files are not saved into the subscription folder.
- **Watermark removal**: uses a fixed region in the bottom-right corner (25% of width × 9.5% of height with insets) and re-encodes video as H.264 CRF 18; the original is preserved. Requires `ffmpeg` with `libx264` (installable from Settings → Tools).
- **4K Tokkit**: import is one-way and schema detection is heuristic; complex or heavily modified schema versions may require extending synonym dictionaries. TikLoad exports are not guaranteed to import into 4K Tokkit.
- **Built-in player**: videos open in the system default application (as in 4K Tokkit); there is no custom video player.
- **One instance per data directory**: the queue supports multiple consumers, but running two desktop windows on the same data directory is not recommended (auto-update scheduler and download folder are shared).
- **yt-dlp** needs network access to GitHub for first-time installation; without internet, set an existing binary path in Settings. TikTok changes its APIs periodically; native extractors have a `yt-dlp` fallback, and the `yt-dlp` binary can be updated from Settings → Tools.

## License

MIT. See [LICENSE](LICENSE).

TikLoad is not affiliated with TikTok, ByteDance, or 4K Download. Use the application for personal archiving in compliance with platform rules and copyright law.
