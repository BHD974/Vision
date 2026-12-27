use super::*;
use axum::{
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(Clone, Default)]
struct Fixture {
    replaced: Arc<AtomicBool>,
    missing: Arc<AtomicBool>,
    messages: Arc<Mutex<Vec<String>>>,
}

fn media(id: u64, codec: &str, resolution: &str) -> Json<Value> {
    Json(json!({"id":id,"movieId":1,"seriesId":1,"size":100,
        "mediaInfo":{"videoCodec":codec,"resolution":resolution}}))
}

impl Fixture {
    fn routes(&self) -> Router {
        let movie = self.replaced.clone();
        let missing = self.missing.clone();
        let episode = self.replaced.clone();
        let messages = self.messages.clone();
        Router::new()
            .route(
                "/api/v3/movie/1",
                get(move || async move {
                    let id = if movie.load(Ordering::SeqCst) { 3 } else { 2 };
                    Json(json!({"id":1,"hasFile":true,"movieFileId":id}))
                }),
            )
            .route(
                "/api/v3/moviefile/2",
                get(move || async move {
                    if missing.load(Ordering::SeqCst) {
                        Err(axum::http::StatusCode::NOT_FOUND)
                    } else {
                        Ok(media(2, "H264", "720p"))
                    }
                }),
            )
            .route(
                "/api/v3/moviefile/3",
                get(|| async { media(3, "AV1", "1080p") }),
            )
            .route(
                "/api/v3/episode/1",
                get(|| async {
                    Json(json!({"id":1,"seriesId":1,"hasFile":true,"episodeFileId":11}))
                }),
            )
            .route(
                "/api/v3/episode/2",
                get(move || async move {
                    let id = if episode.load(Ordering::SeqCst) {
                        13
                    } else {
                        12
                    };
                    Json(json!({"id":2,"seriesId":1,"hasFile":true,"episodeFileId":id}))
                }),
            )
            .route(
                "/api/v3/episodefile/11",
                get(|| async { media(11, "AV1", "1080p") }),
            )
            .route(
                "/api/v3/episodefile/12",
                get(|| async { media(12, "H264", "720p") }),
            )
            .route(
                "/api/v3/episodefile/13",
                get(|| async { media(13, "AV1", "1080p") }),
            )
            .route(
                "/message",
                post(move |Json(body): Json<Value>| {
                    let messages = messages.clone();
                    async move {
                        let title = body["title"].as_str().unwrap();
                        let text = body["message"].as_str().unwrap();
                        let message = format!("{title}\n{text}");
                        messages.lock().unwrap().push(message);
                        Json(json!({"id":42}))
                    }
                }),
            )
    }
}

fn imports(source: Source, replay: bool) -> Incoming {
    let mut incoming = Incoming {
        candidates: vec![],
        entity_ids: BTreeMap::new(),
        series_ids: BTreeMap::new(),
        timestamps: BTreeMap::new(),
    };
    if !replay {
        return incoming;
    }
    let series = matches!(source, Source::Sonarr);
    let count = if series { 2 } else { 1 };
    for id in 1..=count {
        let title = if series {
            incoming.series_ids.insert(id, 1);
            format!("Example\nSeason : 1\nEpisode : {id:02}")
        } else {
            "Example".to_owned()
        };
        incoming.candidates.push(RecentItem {
            id: format!("{}:{id}", source.name()),
            title: format!("{title}\n𝐂𝐨𝐝𝐞𝐜 : H264\n𝐑𝐞́𝐬𝐨𝐥𝐮𝐭𝐢𝐨𝐧 : 720p"),
            kind: if series { "episode" } else { "movie" }.into(),
            added_at: id,
        });
        let episode = if series { id } else { 0 };
        incoming.entity_ids.insert(id, (1, episode));
        incoming.timestamps.insert(id, 100);
    }
    incoming
}

async fn scenario(
    source: Source,
    expiry: &str,
    replacement: u64,
    expected: &[usize],
) -> Vec<String> {
    run(source, expiry, replacement, expected, false).await
}

async fn run(
    source: Source,
    expiry: &str,
    replacement: u64,
    expected: &[usize],
    upgrade: bool,
) -> Vec<String> {
    exercise(source, expiry, replacement, expected, upgrade, false).await
}

async fn exercise(
    source: Source,
    expiry: &str,
    replacement: u64,
    expected: &[usize],
    upgrade: bool,
    disappears: bool,
) -> Vec<String> {
    let fixture = Fixture::default();
    let (base, task) = crate::router_tests::test_server(fixture.routes()).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-codec-{}-{upgrade}-{expiry}-{replacement}-{}-{}",
        source.name(),
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let preferences = NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        delivery_enabled_since: 100,
        sources: crate::gotify::preferences::NotificationSources {
            radarr: true,
            sonarr: true,
            ..Default::default()
        },
        source_activation: crate::gotify::preferences::SourceActivation {
            radarr: 100,
            sonarr: 100,
            ..Default::default()
        },
        ..Default::default()
    };
    let categories: Categories = serde_json::from_value(json!({
        "movies":{"delayMinutes":if upgrade {5} else {0}},
        "tdarr":{"enabled":true,"codecs":["AV1"],"hours":1,"expiry":expiry,"groupSeason":true}
    }))
    .unwrap();
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    let third = match (upgrade, replacement) {
        (true, 300) => 500,
        _ => 3700,
    };
    for (index, now) in [200, 300, third, 3900, 4500].into_iter().enumerate() {
        let state = crate::router_tests::test_state(&dir);
        let missing = disappears && index > 0;
        fixture.missing.store(missing, Ordering::SeqCst);
        fixture.replaced.store(now >= replacement, Ordering::SeqCst);
        *state.tdarr.write().await = Some(settings.clone());
        *state.gotify.write().await = Some(settings.clone());
        if index == 0 {
            preferences_file(&state).save(&preferences).await.unwrap();
            crate::gotify::categories::file(&state)
                .save(&categories)
                .await
                .unwrap();
        }
        let client = ArrClient::new(&settings, state.network_policy)
            .await
            .unwrap();
        let mut incoming = imports(source, index == 0 || index == 4);
        if disappears && index == 0 {
            incoming.candidates[0].title = "Example\nCódec : H264".into();
        }
        if upgrade && (now == replacement || index == 4) {
            incoming.candidates.push(RecentItem {
                id: "radarr:2".into(),
                title: "Replacement".into(),
                kind: "movie_upgrade".into(),
                added_at: 2,
            });
            incoming.entity_ids.insert(2, (1, 0));
            incoming.timestamps.insert(2, replacement);
        }
        deliver(
            &state,
            &client,
            &preferences,
            source,
            incoming,
            &categories,
            now,
            "fr",
        )
        .await
        .unwrap();
        assert_eq!(fixture.messages.lock().unwrap().len(), expected[index]);
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
    let mut messages = fixture.messages.lock().unwrap();
    std::mem::take(&mut *messages)
}

#[tokio::test]
async fn codec_expiry_delivers_once_after_restart() {
    let posts = scenario(Source::Radarr, "warn", u64::MAX, &[0, 0, 1, 1, 1]).await;
    assert!(posts[0].contains("Délai atteint"));
    assert!(posts[0].contains("H264"));
}

fn assert_replacement(body: &str) {
    assert!(body.contains("AV1"));
    assert!(body.contains("1080p"));
    assert!(!body.contains("H264"));
    assert!(!body.contains("720p"));
    assert!(!body.contains("Délai atteint"));
}

#[tokio::test]
async fn current_movie_file_releases_once_before_expiry_after_restart() {
    let posts = scenario(Source::Radarr, "warn", 300, &[0, 1, 1, 1, 1]).await;
    assert_replacement(&posts[0]);
}

#[tokio::test]
async fn mixed_season_releases_once_after_both_files_match() {
    let posts = scenario(Source::Sonarr, "warn", 300, &[0, 1, 1, 1, 1]).await;
    assert_replacement(&posts[0]);
    assert!(posts[0].contains("01-02"));
}

#[tokio::test]
async fn mixed_season_waits_beyond_expiry_until_replacement() {
    let posts = scenario(Source::Sonarr, "wait", 3900, &[0, 0, 0, 1, 1]).await;
    assert_replacement(&posts[0]);
    assert!(posts[0].contains("01-02"));
}

#[tokio::test]
async fn mixed_season_expiry_preserves_each_episodes_technical_details() {
    for expiry in ["warn", "send"] {
        let posts = scenario(Source::Sonarr, expiry, 3900, &[0, 0, 2, 2, 2]).await;
        assert_replacement(&posts[0]);
        assert!(posts[0].contains("Episode : 01"));
        assert!(posts[1].contains("Episode : 02"));
        assert!(posts[1].contains("H264"));
        assert!(!posts[1].contains("AV1"));
        assert_eq!(posts[1].contains("Délai atteint"), expiry == "warn");
    }
}

#[tokio::test]
async fn replacement_inside_window_keeps_one_upgrade_and_reserves_both_ids() {
    let posts = run(Source::Radarr, "warn", 300, &[0, 0, 1, 1, 1], true).await;
    assert_replacement(&posts[0]);
    assert!(posts[0].contains("Film amélioré"));
    assert!(posts[0].contains("Replacement"));
}

#[tokio::test]
async fn replacement_after_window_keeps_distinct_import_and_upgrade() {
    let posts = run(Source::Radarr, "warn", 3900, &[0, 0, 1, 1, 2], true).await;
    assert!(posts[0].contains("H264"));
    assert!(posts[0].contains("Délai atteint"));
    assert_replacement(&posts[1]);
    assert!(posts[1].contains("Film amélioré"));
}

#[tokio::test]
async fn vanished_file_never_confirms_queued_metadata_after_language_change() {
    let expected = [0, 0, 1, 1, 1];
    let posts = exercise(Source::Radarr, "warn", u64::MAX, &expected, false, true).await;
    assert!(posts[0].contains("Dernières données connues — Códec : H264"));
    assert!(posts[0].contains("Délai atteint"));
    assert!(!posts[0].contains("AV1"));
    let expected = [0, 0, 0, 1, 1];
    let posts = exercise(Source::Radarr, "wait", 3900, &expected, false, true).await;
    assert_replacement(&posts[0]);
}

#[tokio::test]
async fn one_slow_file_does_not_serialize_a_season() {
    use axum::extract::Path;
    use std::time::Duration;
    use tokio::sync::Barrier;
    let barrier = Arc::new(Barrier::new(2));
    let app = Router::new()
        .route(
            "/api/v3/episode/:id",
            get(move |Path(id): Path<u64>| {
                let barrier = barrier.clone();
                async move {
                    barrier.wait().await;
                    Json(json!({"id":id,"seriesId":1,"hasFile":true,"episodeFileId":id}))
                }
            }),
        )
        .route(
            "/api/v3/episodefile/:id",
            get(|Path(id): Path<u64>| async move { media(id, "AV1", "1080p") }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let state = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    let client = ArrClient::new(&settings, state.network_policy)
        .await
        .unwrap();
    let mut queue = Queue::default();
    for item in imports(Source::Sonarr, true).candidates {
        let id = item.added_at;
        let entry = Pending {
            item,
            entity: (1, id),
            series: Some(1),
            timestamp: 100,
        };
        queue.entries.insert(id, entry);
    }
    let mut ready = BTreeMap::from([(1, 1), (2, 2)]);
    let policy = serde_json::from_value(json!({
        "enabled":true,"codecs":["AV1"],"hours":1,"expiry":"wait","groupSeason":true
    }))
    .unwrap();
    let check = codec_wait::filter(&client, &mut queue, &mut ready, &policy, 200);
    let result = tokio::time::timeout(Duration::from_secs(5), check).await;
    task.abort();
    assert_eq!(result.unwrap().len(), 2);
}
