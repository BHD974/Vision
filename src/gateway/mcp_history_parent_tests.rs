//! Representative synthetic observations. No real accounts or provider data.
use super::*;
use axum::{extract::Path, routing::get, Json, Router};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::time::{Duration, Instant};

const PLAYS: usize = 10_221;
const FILMS: usize = 572;

fn metadata(id: usize) -> Value {
    match id {
        1..=64 => json!({"ratingKey":id,"type":"movie","Genre":[{"tag":"Drama"}]}),
        101..=164 => json!({"ratingKey":id,"type":"episode","grandparentRatingKey":200+id%4,
            "Guid":[{"id":"tmdb://999"}],"Genre":[{"tag":"Wrong"}]}),
        200..=203 => json!({"ratingKey":id,"type":"show","title":"Same title",
            "Guid":[{"id":format!("tvdb://{id}")}],"Genre":[{"tag":"Crime"},{"tag":"Documentary"}]}),
        _ => Value::Null,
    }
}

fn observations() -> Vec<Value> {
    (0..PLAYS)
        .map(|n| {
            if n < FILMS {
                json!({"source":"plex","kind":"movie","mediaId":1+n%64})
            } else {
                json!({"source":"plex","kind":"episode","mediaId":101+n%64,"viewedAt":n})
            }
        })
        .chain((0..10).map(|_| json!({"source":"quven","kind":"episode","mediaId":101})))
        .collect()
}

#[tokio::test]
async fn missing_parent_is_resolved_durably_without_using_episode_ids_as_series_ids() {
    let dir = std::env::temp_dir().join(format!("parent-proof-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = Router::new().route(
        "/library/metadata/:ids",
        get(move |Path(ids): Path<String>| async move {
            counter.fetch_add(1, Ordering::SeqCst);
            let rows: Vec<_> = ids
                .split(',')
                .rev()
                .map(|id| metadata(id.parse().unwrap()))
                .collect();
            Json(json!({"MediaContainer":{"Metadata":rows}}))
        }),
    );
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let connection = fingerprint(&settings).unwrap();
    let start = Instant::now();
    for _ in 0..2 {
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        let mut rows = observations();
        let end = Instant::now() + Duration::from_secs(10);
        crate::plex::personal_metadata(&c, &mut rows, end, true, &connection, 0).await;
    }
    provider.abort();
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings);
    let mut rows = observations();
    crate::plex::personal_metadata(&c, &mut rows, Instant::now(), true, &connection, 0).await;
    catalogue::fill_missing_genres(&mut rows);
    let input = json!({"source":"plex","group":true,"combined":true,
        "genres":["Policier","Documentaire"]});
    let args = parse(input).unwrap();
    let report = catalogue::filter_events(&mut rows, &args);
    assert_eq!(rows.len(), PLAYS - FILMS);
    assert_eq!(report["genreCoverage"]["eventsWithGenres"], PLAYS);
    assert_eq!(report["genreCoverage"]["unknownEvents"], 10);
    assert_eq!(rows[0]["catalogue"]["genreScope"], "series");
    assert_eq!(rows[0]["parentIdentityEvidence"], "plexEpisodeMetadata");
    assert!(!rows[0].to_string().contains("tmdb://999"));
    assert_eq!(groups::summarize(&rows).len(), 4);
    let requests = calls.load(Ordering::SeqCst);
    assert_eq!(requests, 9);
    let metric = json!({"events":PLAYS+10,"withGenres":PLAYS,"requests":requests,
        "elapsedMs":start.elapsed().as_millis(),"series":4});
    writeln!(std::io::stdout(), "INFINITY_PERSONAL {metric}").unwrap();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn indexed_queries_never_dispatch_metadata_and_worker_throttle_survives_restart() {
    let dir = std::env::temp_dir().join(format!("personal-local-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = Router::new().fallback(move || async move {
        counter.fetch_add(1, Ordering::SeqCst);
        let status = axum::http::StatusCode::TOO_MANY_REQUESTS;
        (status, [("retry-after", "600")])
    });
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let connection = fingerprint(&settings).unwrap();
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let event = json!({"kind":"movie","mediaId":1,"historyGenres":["Drama"]});
    let mut items = vec![event.clone()];
    let args = parse(json!({"source":"plex","indexed":true,"group":true})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let binding = Some((connection.as_str(), 0));
    catalogue::enrich(&c, &mut items, deadline, &args, binding).await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(items[0]["catalogue"]["genres"], json!(["Drama"]));
    for _ in 0..2 {
        let worker = crate::router_tests::test_state(&dir);
        *worker.plex.write().await = Some(settings.clone());
        let mut batch = vec![event.clone()];
        let limit = Instant::now() + Duration::from_secs(10);
        crate::plex::personal_metadata(&worker, &mut batch, limit, false, &connection, 0).await;
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
