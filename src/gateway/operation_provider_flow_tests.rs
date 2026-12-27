//! End-to-end delegated ARR and Lidarr tests with disposable loopback services.
use super::*;
use axum::{routing::get, Router};
use std::sync::{Arc, Mutex as StdMutex};

const ARTIST: &str = "12345678-1234-1234-1234-123456789abc";
type Writes = Arc<StdMutex<Vec<Value>>>;

fn service(writes: Writes, invalid_movie_receipt: bool) -> Router {
    let movies = writes.clone();
    let series = writes.clone();
    Router::new()
        .route(
            "/api/v3/movie",
            get(|| async { Json(json!([])) }).post(move |Json(mut body): Json<Value>| {
                let store = movies.clone();
                async move {
                    store.lock().unwrap().push(body.clone());
                    body["id"] = json!(if invalid_movie_receipt { 0 } else { 101 });
                    (StatusCode::CREATED, Json(body))
                }
            }),
        )
        .route(
            "/api/v3/series",
            get(|| async { Json(json!([])) }).post(move |Json(mut body): Json<Value>| {
                let store = series.clone();
                async move {
                    store.lock().unwrap().push(body.clone());
                    body["id"] = json!(102);
                    (StatusCode::CREATED, Json(body))
                }
            }),
        )
        .route(
            "/api/v3/movie/lookup",
            get(|| async { Json(json!([{"id":0,"tmdbId":42,"title":"Film"}])) }),
        )
        .route(
            "/api/v3/series/lookup",
            get(|| async {
                Json(json!([{"id":0,"tvdbId":902,"title":"Series","seasons":[
                    {"seasonNumber":0},{"seasonNumber":1},{"seasonNumber":2}]}]))
            }),
        )
        .route(
            "/api/v3/rootfolder",
            get(|| async { Json(json!([{"id":1,"path":"/media"}])) }),
        )
        .route(
            "/api/v3/qualityprofile",
            get(|| async { Json(json!([{"id":2,"name":"HD"}])) }),
        )
        .route(
            "/api/v1/artist",
            get(|| async { Json(json!([])) }).post(move |Json(mut body): Json<Value>| {
                let store = writes.clone();
                async move {
                    store.lock().unwrap().push(body.clone());
                    body["id"] = json!(103);
                    (StatusCode::CREATED, Json(body))
                }
            }),
        )
        .route(
            "/api/v1/artist/lookup",
            get(|| async {
                Json(json!([{"id":0,"foreignArtistId":ARTIST,"artistName":"Example"}]))
            }),
        )
        .route(
            "/api/v1/rootfolder",
            get(|| async { Json(json!([{"id":1,"path":"/music"}])) }),
        )
        .route(
            "/api/v1/qualityprofile",
            get(|| async { Json(json!([{"id":2,"name":"Lossless"}])) }),
        )
        .route(
            "/api/v1/metadataprofile",
            get(|| async { Json(json!([{"id":3,"name":"Albums"}])) }),
        )
}

async fn call(c: &Shared, args: Value) -> Result<Value, ApiError> {
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    handle(c, &origin, &credential, args).await
}

#[tokio::test]
async fn all_arr_providers_require_fresh_exact_consent_and_store_receipts() {
    verify_arr_receipts("anime").await;
}

#[tokio::test]
async fn standard_series_fixture() {
    verify_arr_receipts("standard").await;
}

async fn verify_arr_receipts(series_type: &str) {
    let dir = std::env::temp_dir().join(format!("vision-provider-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let writes = Writes::default();
    let (url, task) = crate::router_tests::test_server(service(writes.clone(), false)).await;
    let service_settings = crate::models::RadarrSettings {
        url,
        api_key: "test-service-token".into(),
    };
    *c.settings.write().await = Some(service_settings.clone());
    *c.sonarr.write().await = Some(service_settings.clone());
    *c.lidarr.write().await = Some(service_settings);
    let mut config = settings();
    config.keys[0]
        .scopes
        .extend(["execute_sonarr_add".into(), "execute_lidarr_add".into()]);
    *c.gateway.settings.write().await = config;

    let operations = [
        json!({"operation":"film_add","tmdb_id":42,"root_folder_id":1,
            "quality_profile_id":2,"monitored":false}),
        json!({"operation":"series_add","tvdb_id":902,"root_folder_id":1,
            "quality_profile_id":2,"series_type":series_type,"seasons":[0,2]}),
        json!({"operation":"artist_add","musicbrainz_id":ARTIST,"root_folder_id":1,
            "quality_profile_id":2,"metadata_profile_id":3}),
    ];
    for (index, intent) in operations.into_iter().enumerate() {
        let prepared = call(&c, json!({"action":"prepare","intent":intent}))
            .await
            .unwrap();
        assert_eq!(prepared["provider_validated"], true);
        assert_eq!(prepared["execution_available"], true);
        let selection = &prepared["provider_evidence"]["selection"];
        assert!(selection.get("root_folder").is_none());
        let label = if index == 2 { "music" } else { "media" };
        assert_eq!(selection["root_folder_label"], label);
        assert!(!prepared.to_string().contains("/media"));
        assert!(!prepared.to_string().contains("/music"));
        assert_eq!(writes.lock().unwrap().len(), index);
        let id = prepared["confirmation_id"].clone();
        let confirm = json!({"action":"confirm","intent":intent,"confirmation_id":id,
            "assistant_attests_user_confirmation":true});
        let mut modified = confirm.clone();
        modified["intent"]["quality_profile_id"] = json!(99);
        assert!(call(&c, modified).await.is_err());
        let (first, replay) = tokio::join!(call(&c, confirm.clone()), call(&c, confirm));
        assert_ne!(first.is_ok(), replay.is_ok());
        let result = first.or(replay).unwrap();
        assert_eq!(result["human_approval_verified"], false);
        assert_eq!(result["execution"]["requestId"], 101 + index as u64);
        let observed = call(&c, json!({"action":"status","confirmation_id":id}))
            .await
            .unwrap();
        assert_eq!(observed["execution"]["state"], "submitted");
        assert_eq!(writes.lock().unwrap().len(), index + 1);
    }
    {
        let rows = writes.lock().unwrap();
        assert_eq!(rows[0]["monitored"], false);
        assert_eq!(rows[0]["addOptions"]["searchForMovie"], false);
        assert_eq!(rows[1]["seriesType"], series_type);
        assert_eq!(rows[1]["seasons"][0]["monitored"], true);
        assert_eq!(rows[1]["seasons"][1]["monitored"], false);
        assert_eq!(rows[1]["seasons"][2]["monitored"], true);
        assert_eq!(rows[1]["addOptions"]["searchForMissingEpisodes"], false);
        assert_eq!(rows[2]["foreignArtistId"], ARTIST);
        assert_eq!(rows[2]["metadataProfileId"], 3);
        assert_eq!(rows[2]["addOptions"]["searchForMissingAlbums"], false);
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn invalid_receipt_survives_restart_without_a_second_provider_write() {
    let dir = std::env::temp_dir().join(format!("vision-uncertain-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let writes = Writes::default();
    let (url, task) = crate::router_tests::test_server(service(writes.clone(), true)).await;
    let service_settings = crate::models::RadarrSettings {
        url,
        api_key: "test-service-token".into(),
    };
    *c.settings.write().await = Some(service_settings.clone());
    *c.gateway.settings.write().await = settings();
    let intent = json!({"operation":"film_add","tmdb_id":42,"root_folder_id":1,
        "quality_profile_id":2,"monitored":false});
    let prepare = json!({"action":"prepare","intent":intent});
    let prepared = call(&c, prepare.clone()).await.unwrap();
    let id = prepared["confirmation_id"].clone();
    let confirm = json!({"action":"confirm","intent":intent,"confirmation_id":id,
        "assistant_attests_user_confirmation":true});
    assert!(call(&c, confirm.clone()).await.is_err());
    assert_eq!(writes.lock().unwrap().len(), 1);
    drop(c);

    let restored = crate::router_tests::test_state(&dir);
    *restored.settings.write().await = Some(service_settings);
    *restored.gateway.settings.write().await = settings();
    let state = call(&restored, json!({"action":"status","confirmation_id":id}))
        .await
        .unwrap();
    assert_eq!(state["execution"]["state"], "outcome_unknown");
    assert_eq!(state["nextStep"], "investigate_unknown_outcome");
    assert!(call(&restored, confirm).await.is_err());
    assert!(call(&restored, prepare).await.is_err());
    assert_eq!(writes.lock().unwrap().len(), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn slow_sonarr_override_is_pending_on_both_transports_without_challenge() {
    verify_unavailable_sonarr(true).await;
}

#[tokio::test]
async fn sonarr_bad_gateway_is_redacted_without_override_or_retry() {
    verify_unavailable_sonarr(false).await;
}

async fn verify_unavailable_sonarr(pending: bool) {
    use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const TOKEN: &str = "agw_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TOOL: &str = "vision_operation_confirmation";
    let reads = Arc::new(AtomicUsize::new(0));
    let writes = Arc::new(AtomicUsize::new(0));
    let observed_reads = reads.clone();
    let observed_writes = writes.clone();
    let app = Router::new()
        .route(
            "/api/v3/episode/8",
            get(|| async { Json(json!({"id":8,"seriesId":7})) }),
        )
        .route(
            "/api/v3/release",
            get(move || async move {
                observed_reads.fetch_add(1, Ordering::SeqCst);
                if pending {
                    std::future::pending::<()>().await;
                }
                (StatusCode::BAD_GATEWAY, "private-sonarr-error")
            })
            .post(move || async move {
                observed_writes.fetch_add(1, Ordering::SeqCst);
                StatusCode::CONFLICT
            }),
        );
    let (url, provider_task) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!("vision-op08-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    *c.sonarr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-service-token".into(),
    });
    let mut grant = key("op08", TOKEN, "execute_arr_grab");
    grant.scopes.push("libraries".into());
    configure(&c, vec![grant.clone()]).await;
    let (base, task) = crate::router_tests::test_server(crate::build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let prepare = json!({"action":"prepare","intent":{
        "operation":"release_grab","accept_profile_score":true,
        "selection":{"source":"sonarr","seriesId":7,"episodeId":8,
            "selectionRef":"a".repeat(64)}
    }});
    let (status, denied) = invoke(&client, &base, REST, TOKEN, TOOL, prepare.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(denied["arrFailure"], "permissionDenied");
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    grant.scopes.push("execute_arr_override".into());
    configure(&c, vec![grant]).await;
    for path in [MCP, REST] {
        let (status, body) = invoke(&client, &base, path, TOKEN, TOOL, prepare.clone()).await;
        if pending {
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(body["arrFailure"], "searchPending");
        } else {
            assert_eq!(status, StatusCode::BAD_GATEWAY);
            assert_eq!(body["arrFailure"], "providerUnavailable");
        }
        assert!(!body.to_string().contains("private-sonarr-error"));
        assert_eq!(body["retryAllowed"], false);
        assert!(body.get("confirmation_id").is_none());
        assert!(body.get("provider_evidence").is_none());
        assert!(!body.to_string().contains("test-service-token"));
    }
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    assert!(grab::file(&c.gateway)
        .load_or_default()
        .await
        .unwrap()
        .is_empty());
    task.abort();
    provider_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
