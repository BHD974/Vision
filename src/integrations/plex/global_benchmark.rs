//! Synthetic loopback baseline for the global report path.
use super::*;
use std::io::Write;
use std::time::Instant;

const FILMS: u64 = 10_000;
const EVENTS: u64 = 150_000;

fn cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    Some(fields.next()?.parse::<u64>().ok()? + fields.next()?.parse::<u64>().ok()?)
}

fn peak_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[tokio::test]
async fn representative_global_scan() {
    let dir = std::env::temp_dir().join(format!("global-scale-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (settings, provider, _, bytes) = fixture(FILMS, EVENTS).await;
    let key = digest_token(&format!("volume\0{}\0{}", settings.url, settings.api_key));
    let cpu = cpu_ticks();
    let started = Instant::now();
    let mut first_ms = None;
    let mut requests = 0;
    let mut passes = 0;
    let mut busy = 0;
    loop {
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        let scan = report(c.clone(), json!({"mode":"watched"}), false);
        let read = report(c, json!({"advance":false}), false);
        let (result, concurrent) = tokio::join!(biased; scan, read);
        let concurrent = concurrent.unwrap();
        if concurrent["reason"] == "indexBusy" {
            busy += 1;
        }
        if passes > 0 {
            assert_eq!(concurrent["pageRequests"], 0, "{concurrent}");
            assert!(concurrent["observedHistoryRows"].as_u64().unwrap() > 0);
            assert_eq!(concurrent["sharedProbe"], true);
        }
        let result = result.unwrap();
        passes += 1;
        assert!(passes <= (FILMS + EVENTS) / PAGE);
        assert_eq!(result["interrupted"], false);
        requests += result["pageRequests"].as_u64().unwrap();
        if first_ms.is_none() && !result["items"].as_array().unwrap().is_empty() {
            first_ms = Some(started.elapsed().as_millis());
        }
        if result["scanFinished"] == true {
            assert_eq!(result["matched"], FILMS / 2);
            assert_eq!(result["observedHistoryRows"], EVENTS);
            break;
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(busy, 0);
    assert_eq!(requests, (FILMS + EVENTS) / PAGE);
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings);
    let path = c.gateway.playback_path(&key);
    let size = std::fs::metadata(path).unwrap().len();
    let app = Router::new().route(
        "/report",
        get(move || async move {
            let input = json!({"advance":false,"mode":"watched"});
            Json(report(c, input, false).await.unwrap())
        }),
    );
    let (url, endpoint) = crate::router_tests::test_server(app).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut samples = Vec::new();
    for index in 0..=20 {
        let before = Instant::now();
        let response = client.get(format!("{url}/report")).send().await.unwrap();
        let data = response.json::<Value>().await.unwrap();
        let micros = before.elapsed().as_micros();
        assert_eq!(data["matched"], FILMS / 2);
        assert_eq!(data["pageRequests"], 0);
        if index > 0 {
            samples.push(micros);
        }
    }
    samples.sort_unstable();
    let ticks = cpu.zip(cpu_ticks()).map(|(a, b)| b - a);
    let metrics = json!({
        "firstMs":first_ms.unwrap(), "scanMs":elapsed.as_millis(),
        "eventsPerSecond":EVENTS as f64 / elapsed.as_secs_f64(),
        "passes":passes, "busy":busy, "pages":requests, "dbBytes":size,
        "pageBytes":bytes.load(Ordering::Relaxed), "processTicks":ticks,
        "peakKiB":peak_kib(), "p50us":(samples[9]+samples[10])/2, "p95us":samples[18]
    });
    writeln!(std::io::stdout(), "INFINITY_METRIC {metrics}").unwrap();
    endpoint.abort();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn throttled_page_stops_the_whole_pass() {
    let dir = std::env::temp_dir().join(format!("global-limit-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"limited"}})) }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
            }),
        )
        .fallback(|| async { axum::http::StatusCode::TOO_MANY_REQUESTS });
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    });
    let result = report(c, json!({}), false).await.unwrap();
    assert_eq!(result["pageRequests"], 1);
    assert_eq!(result["interrupted"], true);
    assert_eq!(result["rateLimited"], true);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn shared_probe_is_bound_to_the_live_pass_and_configuration() {
    let dir = std::env::temp_dir().join(format!("global-share-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (settings, provider, _, _) = fixture(10, 10).await;
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let initial = report(c.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(initial["matched"], 5);
    let mut pass = snapshot::access(&c, true).await.unwrap();
    assert!(snapshot::access(&c, true).await.is_none());
    assert!(pass.key(&c, &settings, 0).await.is_ok());
    provider.abort();
    let _ = provider.await;

    let input = json!({"mode":"watched","advance":false});
    let read = report(c.clone(), input.clone(), false).await.unwrap();
    assert_eq!(read["matched"], 5);
    assert_eq!(read["sharedProbe"], true);
    assert_eq!(read["pageRequests"], 0);
    c.gateway.playback_revision.fetch_add(1, Ordering::SeqCst);
    let changed = report(c.clone(), input.clone(), false).await.unwrap();
    assert_eq!(changed["items"], json!([]));
    drop(pass);
    let offline = report(c.clone(), input, false).await.unwrap();
    assert_eq!(offline["reason"], "plexUnavailable");
    assert!(snapshot::access(&c, true).await.is_some());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn autonomous_schedule_survives_restart_and_pause_without_assistant_calls() {
    use axum::extract::State;
    use collector::{configure, status, tick, Command};

    let dir = std::env::temp_dir().join(format!("global-auto-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (settings, provider, seen, _) = fixture(100, 100).await;
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let time = crate::security::session::now();
    tick(&c, time).await.unwrap();
    assert!(seen.lock().unwrap().is_empty());
    let start = || Command::Start {
        interval_seconds: 10,
        pages: 2,
    };
    let state = || State(c.clone());
    let _ = configure(state(), Json(start())).await.unwrap();
    tick(&c, time).await.unwrap();
    let first = status(state()).await.unwrap().0;
    assert_eq!(first["progress"]["observedHistoryRows"], 50);
    assert_eq!(first["progress"]["observedCatalogueRows"], 50);
    assert_eq!(first["progress"]["pageRequests"], 2);
    let same = configure(state(), Json(start())).await.unwrap().0;
    assert_eq!(same, first);
    let _ = configure(state(), Json(Command::Pause)).await.unwrap();
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(settings);
    let state = || State(restarted.clone());
    let due = first["nextAtUnix"].as_u64().unwrap();
    tick(&restarted, due).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![0]);
    let _ = configure(state(), Json(Command::Resume)).await.unwrap();
    tick(&restarted, due).await.unwrap();
    let done = status(state()).await.unwrap().0;
    assert_eq!(done["phase"], "finished");
    assert_eq!(done["progress"]["observedHistoryRows"], 100);
    assert_eq!(*seen.lock().unwrap(), vec![0, 50]);
    let input = json!({"mode":"watched","advance":true});
    let result = indexed(restarted.clone(), input, false).await.unwrap();
    assert_eq!(result["matched"], 50);
    assert_eq!(result["pageRequests"], 0);
    let input = json!({"refresh":true,"restartScan":true});
    assert!(indexed(restarted, input, false).await.is_none());
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn changing_plex_configuration_does_not_reactivate_a_previous_plan() {
    use axum::extract::State;
    use collector::{configure, status, tick, Command};

    let dir = std::env::temp_dir().join(format!("global-switch-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (a, provider, seen, _) = fixture(100, 100).await;
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(a.clone());
    let _ = configure(
        State(c.clone()),
        Json(Command::Start {
            interval_seconds: 10,
            pages: 2,
        }),
    )
    .await
    .unwrap();
    let time = crate::security::session::now();
    tick(&c, time).await.unwrap();
    let first = status(State(c.clone())).await.unwrap().0;
    assert_eq!(first["phase"], "scheduled");
    let due = first["nextAtUnix"].as_u64().unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![0]);

    let mut b = a.clone();
    b.api_key = "alternate-fixture-token".into();
    let _ = super::super::super::settings::save(State(c.clone()), Json(b))
        .await
        .unwrap();
    let _ = super::super::super::settings::save(State(c.clone()), Json(a.clone()))
        .await
        .unwrap();

    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(a.clone());
    let restored = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(restored["phase"], "disabled");
    tick(&restarted, due).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![0]);

    let _ = configure(
        State(restarted.clone()),
        Json(Command::Start {
            interval_seconds: 10,
            pages: 2,
        }),
    )
    .await
    .unwrap();
    let _ = super::super::super::settings::save(State(restarted.clone()), Json(a))
        .await
        .unwrap();
    let resumed = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(resumed["phase"], "scheduled");
    tick(&restarted, due).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![0, 50]);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn autonomous_volume_survives_restarts_without_assistant_driven_progress() {
    use axum::extract::State;
    use collector::{configure, status, tick, Command};

    let dir = std::env::temp_dir().join(format!("global-worker-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (settings, provider, seen, bytes) = fixture(FILMS, EVENTS).await;
    let key = digest_token(&format!("volume\0{}\0{}", settings.url, settings.api_key));
    let instance = || crate::router_tests::test_state(&dir);
    let initial = instance();
    *initial.plex.write().await = Some(settings.clone());
    let command = Command::Start {
        interval_seconds: 5,
        pages: LARGE_PASS_STEPS,
    };
    let _ = configure(State(initial.clone()), Json(command))
        .await
        .unwrap();
    let mut due = crate::security::session::now();
    let mut passes = 0;
    let mut pages = 0;
    let cpu = cpu_ticks();
    let started = Instant::now();
    let mut first_ms = None;
    loop {
        let c = instance();
        *c.plex.write().await = Some(settings.clone());
        // Advance the clock only between passes. Reads never drive the scheduler.
        let (one, two) = tokio::join!(tick(&c, due), tick(&c, due));
        one.unwrap();
        two.unwrap();
        let data = status(State(c.clone())).await.unwrap().0;
        let progress = &data["progress"];
        assert_eq!(progress["interrupted"], false);
        let count = progress["pageRequests"].as_u64().unwrap();
        assert!((1..=LARGE_PASS_STEPS as u64).contains(&count));
        pages += count;
        passes += 1;
        assert!(pages <= (FILMS + EVENTS) / PAGE);
        let rows = progress["observedHistoryRows"].as_u64().unwrap()
            + progress["observedCatalogueRows"].as_u64().unwrap();
        assert_eq!(rows, pages * PAGE);
        if first_ms.is_none() {
            let args = json!({"mode":"watched"});
            let positive = indexed(c, args, false).await.unwrap();
            assert_eq!(positive["pageRequests"], 0);
            assert!(!positive["items"].as_array().unwrap().is_empty());
            first_ms = Some(started.elapsed().as_millis());
        }
        if data["phase"] == "finished" {
            assert_eq!(progress["observedHistoryRows"], EVENTS);
            assert_eq!(progress["observedCatalogueRows"], FILMS);
            assert_eq!(progress["coverageComplete"], true);
            break;
        }
        assert_eq!(data["phase"], "scheduled");
        due = data["nextAtUnix"].as_u64().unwrap();
    }
    let elapsed = started.elapsed();
    assert_eq!(pages, (FILMS + EVENTS) / PAGE);
    assert_eq!(seen.lock().unwrap().len() as u64, FILMS / PAGE);
    let size = std::fs::metadata(initial.gateway.playback_path(&key)).unwrap();
    let metrics = json!({
        "firstMs":first_ms.unwrap(),"elapsedMsExcludingCadence":elapsed.as_millis(),
        "eventsPerSecond":EVENTS as f64 / elapsed.as_secs_f64(),
        "passes":passes,"pages":pages,"dbBytes":size.len(),"pageBytes":bytes.load(Ordering::Relaxed),
        "peakKiB":peak_kib(),"processTicks":cpu.zip(cpu_ticks()).map(|(a,b)| b-a)
    });
    writeln!(std::io::stdout(), "INFINITY_WORKER {metrics}").unwrap();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
