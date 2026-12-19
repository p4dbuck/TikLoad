//! Live network checks against real TikTok endpoints. Ignored by default so
//! `cargo test` stays deterministic and offline; run with:
//! `cargo test -p tokload-core --test live -- --ignored --nocapture` (see Cargo.toml for the exact package name).

use tokload_core::SubscriptionKind;
use tokload_core::extract::native::NativeClient;

#[tokio::test]
#[ignore = "requires network access to TikTok"]
async fn creator_feed_returns_paginated_items() {
    let client = NativeClient::new(None).unwrap();
    let started = std::time::Instant::now();
    // 35 items forces at least three pages (15 items per page) to validate cursor pagination.
    let result = client.fetch_user("tiktok", Some(35)).await.unwrap();
    println!(
        "fetched {} items in {:?}",
        result.items.len(),
        started.elapsed()
    );
    assert_eq!(result.items.len(), 35);
    let unique: std::collections::HashSet<&str> = result
        .items
        .iter()
        .map(|m| m.platform_id.as_str())
        .collect();
    assert_eq!(unique.len(), 35, "pages must not repeat items");
    assert!(!result.complete, "limit stops pagination early");
    assert_eq!(result.provider, "tiktok-web");
    let first = &result.items[0];
    assert_eq!(first.platform_id.len(), 19);
    assert!(first.web_url.contains("/video/"));
    assert!(first.create_time.unwrap_or(0) > 1_600_000_000);
    assert!(first.cover_url.is_some());
    println!(
        "first: {} {:?} {:?}",
        first.platform_id, first.title, first.create_time
    );
    let profile = &result.profile;
    assert!(
        profile
            .external_id
            .as_deref()
            .unwrap_or("")
            .starts_with("MS4wLjAB"),
        "secUid extracted"
    );
}

#[tokio::test]
#[ignore = "requires network access to TikTok"]
async fn music_feed_returns_items_with_stats() {
    let client = NativeClient::new(None).unwrap();
    let result = client
        .fetch_music("6956990112127585029", Some(3))
        .await
        .unwrap();
    assert_eq!(result.items.len(), 3);
    assert_eq!(result.provider, "tiktok-music");
    let first = &result.items[0];
    assert!(!first.platform_id.is_empty());
    assert!(first.stats.views > 0);
    println!(
        "music first: {} {:?} views={}",
        first.platform_id, first.music_title, first.stats.views
    );
}

#[tokio::test]
#[ignore = "requires network access to TikTok"]
async fn hashtag_embed_fallback_returns_recent_items() {
    let client = NativeClient::new(None).unwrap();
    let result = client.fetch_hashtag_embed("funny").await.unwrap();
    assert!(!result.items.is_empty());
    assert!(
        !result.complete,
        "embed feed is always a partial recent window"
    );
    assert!(result.items[0].web_url.contains("/video/"));
    println!(
        "embed hashtag items: {} first={:?}",
        result.items.len(),
        result.items[0].title
    );
}

#[tokio::test]
#[ignore = "requires network access to TikTok"]
async fn target_parser_types_are_supported() {
    // Guardrail: kinds accepted by the public API for new subscriptions.
    for kind in [
        SubscriptionKind::User,
        SubscriptionKind::Hashtag,
        SubscriptionKind::Sound,
        SubscriptionKind::Video,
        SubscriptionKind::Collection,
        SubscriptionKind::Liked,
        SubscriptionKind::Favorites,
    ] {
        assert!(tokload_core::Engine::ensure_kind_supported(kind).is_ok());
    }
    assert!(tokload_core::Engine::ensure_kind_supported(SubscriptionKind::Trending).is_err());
}
