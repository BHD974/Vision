use super::*;

#[cfg(test)]
#[test]
fn media_search_matches_aliases_without_exposing_paths() {
    let value = json!({"movies":[{"id":1,"title":"Alien","alternateTitles":["Le huitième passager"],
        "rootFolderPath":"/private","relativePath":"secret.mkv"},{"id":2,"title":"Other"}]});
    let result = search_projection(&value, "movies", "PASSAGER", 0, None, None);
    assert_eq!(result["matches"].as_array().unwrap().len(), 1);
    assert_eq!(result["matches"][0]["id"], 1);
    assert!(!result.to_string().contains("/private"));
    assert!(!result.to_string().contains("secret.mkv"));
}

#[cfg(test)]
#[test]
fn media_search_finds_title_beyond_library_sample() {
    let mut movies: Vec<Value> = (1..=6668)
        .map(|id| json!({"id":id,"title":format!("Other {id}")}))
        .collect();
    movies.push(json!({"id":6669,"title":"Example Horizon"}));
    let result = search_projection(
        &json!({"movies":movies}),
        "movies",
        "example horizon",
        0,
        None,
        None,
    );
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 6669);
    assert_eq!(result["hasMore"], false);
}

#[cfg(test)]
#[test]
fn media_search_prioritizes_exact_matches_and_filters_year() {
    let value = json!({"movies":[{"id":1,"title":"Alien 3","year":1992},
        {"id":2,"title":"Alien","year":1979,"tmdbId":348}]});
    let result = search_projection(&value, "movies", "alien", 0, None, None);
    assert_eq!(result["matches"][0]["id"], 2);
    assert_eq!(result["matches"][0]["tmdbId"], 348);
    let result = search_projection(&value, "movies", "alien", 0, Some(1992), None);
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 1);
    let result = search_projection(&value, "movies", "alien", 1, None, None);
    assert_eq!(result["matches"][0]["id"], 1);
    assert_eq!(result["hasMore"], false);
}

#[cfg(test)]
#[test]
fn media_search_normalizes_accents_and_matches_external_ids() {
    let value = json!({"movies":[{"id":1,"title":"Le Géant de fer","tmdbId":10386,
        "imdbId":"tt0129167"},{"id":2,"title":"Other"}]});
    for query in ["GEANT", "ge\u{0301}ant", "tmdb:10386", "imdb:tt0129167"] {
        let result = search_projection(&value, "movies", query, 0, None, None);
        assert_eq!(result["total"], 1);
        assert_eq!(result["matches"][0]["id"], 1);
    }
    assert_eq!(
        search_projection(&value, "movies", "tmdb:103", 0, None, None)["total"],
        0
    );
}

#[cfg(test)]
#[test]
fn media_search_combines_genre_and_year() {
    let value = json!({"movies":[{"id":1,"title":"Alien","year":1979,"genres":["Horror"]},
        {"id":2,"title":"Alien","year":1979,"genres":["Comedy"]}]});
    let french = search_projection(&value, "movies", "alien", 0, Some(1979), Some("horreur"));
    let result = search_projection(&value, "movies", "alien", 0, Some(1979), Some("horror"));
    assert_eq!(french, result);
    assert_eq!(result["snapshotStable"], false);
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 1);
}

#[cfg(test)]
#[test]
fn consolidated_search_validates_media_type_and_season() {
    for (input, valid) in [
        (
            json!({"query":"Example","mediaType":"series","includeDetails":true,"season":2}),
            true,
        ),
        (
            json!({"query":"Example","mediaType":"movie","includeDetails":true,"season":2}),
            false,
        ),
        (json!({"query":"Example","includeDetails":true}), false),
        (
            json!({"query":"Example","mediaType":"series","includeDetails":true,"offset":1}),
            false,
        ),
    ] {
        let args: SearchArgs = serde_json::from_value(input).unwrap();
        assert_eq!(args.valid(false), valid);
    }
}

#[cfg(test)]
#[test]
fn media_search_handles_punctuation_without_merging_identities() {
    let value = json!({"movies":[
        {"id":1,"title":"Example: Horizon","year":2020},
        {"id":2,"title":"Example Horizon","year":2021},
        {"id":3,"title":"Example Horizon Returns","year":2022}
    ]});
    let result = search_projection(&value, "movies", "example horizon", 0, None, None);
    assert_eq!(result["total"], 3);
    assert_eq!(result["matches"][0]["id"], 2);
    assert_eq!(result["matches"][1]["id"], 1);
    assert_eq!(unique_media_id(&result), None);
}

#[test]
fn structured_aliases_preserve_distinct_years() {
    let value = json!({"movies":[
        {"id":1,"year":2001,"alternateTitles":[{"title":"La traversée"}]},
        {"id":2,"year":2024,"alternateTitles":[{"title":"La traversée"}]}
    ]});
    let result = search_projection(&value, "movies", "la traversee", 0, Some(2024), None);
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["id"], 2);
}

#[test]
fn subtitle_is_a_hint_and_never_opens_details() {
    let value = json!({"movies":[{"id":7,"title":"Les marées"}]});
    let result = search_projection(&value, "movies", "Saga : Les marees", 0, None, None);
    assert_eq!(result["total"], 1);
    assert_eq!(details_reason(&result), "unverifiedSubtitle");
    assert_eq!(unique_media_id(&result), None);
    let exact = search_projection(&value, "movies", "Les marées", 0, None, None);
    assert_eq!(unique_media_id(&exact), Some(7));
}

#[test]
fn series_search_handles_original_titles_and_rejects_empty_identities() {
    let value = json!({"series":[
        {"id":7,"title":"Example","originalTitle":"La Rivière","tvdbId":123},
        {"id":8,"title":"Example Returns","tvdbId":""}
    ]});
    let search = |q| search_projection(&value, "series", q, 0, None, None);
    assert_eq!(unique_media_id(&search("la riviere")), Some(7));
    assert_eq!(unique_media_id(&search("TVDB: 123")), Some(7));
    assert_eq!(search("tvdb:")["total"], 0);
    assert_eq!(search("\u{0301}")["total"], 0);
}

#[tokio::test]
async fn series_lookup_reads_only_the_catalog_and_keeps_aliases() {
    use axum::{routing::get, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let requests = Arc::new(AtomicUsize::new(0));
    let root_calls = requests.clone();
    let app = Router::new()
        .route(
            "/api/v3/series",
            get(|| async {
                Json(json!([{"id":7,"title":"Example","originalTitle":"Original",
                    "alternateTitles":["Other name",{"title":"Another name"}],
                    "monitored":false,"qualityProfileId":4,"seriesType":"anime",
                    "rootFolderPath":"private","overview":"private"}]))
            }),
        )
        .route(
            "/api/v3/rootfolder",
            get(move || async move {
                root_calls.fetch_add(1, Ordering::SeqCst);
                Json(json!([]))
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    *c.sonarr.write().await = Some(crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    });
    for query in ["Original", "Other name", "Another name"] {
        let args = serde_json::from_value(json!({"query":query,"mediaType":"series"})).unwrap();
        let result = search_media(c.clone(), args).await;
        assert_eq!(unique_media_id(&result["series"]), Some(7));
        let item = &result["series"]["matches"][0];
        assert_eq!(item["monitored"], false);
        assert_eq!(item["qualityProfileId"], 4);
        assert_eq!(item["seriesType"], "anime");
        assert!(!result.to_string().contains("private"));
    }
    task.abort();
    assert_eq!(requests.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn movie_aliases_keep_remakes_distinct_without_reading_roots() {
    use axum::{routing::get, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let requests = Arc::new(AtomicUsize::new(0));
    let roots = requests.clone();
    let app = Router::new()
        .route(
            "/api/v3/movie",
            get(|| async {
                Json(json!([
                    {"id":1,"year":2001,"title":"First","alternateTitles":["La jetée bleue"],
                        "monitored":true,"isAvailable":false,"minimumAvailability":"released","qualityProfileId":5,
                        "movieFile":{"relativePath":"private","mediaInfo":{"videoCodec":"AV1"}}},
                    {"id":2,"year":2024,"title":"Second","rootFolderPath":"private",
                        "alternateTitles":[{"title":"La jetée bleue","path":"private"}]}
                ]))
            }),
        )
        .route(
            "/api/v3/rootfolder",
            get(move || async move {
                roots.fetch_add(1, Ordering::SeqCst);
                Json(json!([]))
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    *c.settings.write().await = Some(crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    });
    let mut query = json!({"query":"La jetee bleue","mediaType":"movie"});
    let args = serde_json::from_value(query.clone()).unwrap();
    let all = search_media(c.clone(), args).await;
    assert_eq!(all["movies"]["total"], 2);
    assert_eq!(unique_media_id(&all["movies"]), None);
    assert!(!all.to_string().contains("private"));
    query["year"] = json!(2001);
    let movie = search_media(c.clone(), serde_json::from_value(query).unwrap()).await;
    assert_eq!(unique_media_id(&movie["movies"]), Some(1));
    let item = &movie["movies"]["matches"][0];
    assert_eq!(item["videoCodec"], "AV1");
    assert_eq!(item["monitored"], true);
    assert_eq!(item["isAvailable"], false);
    assert_eq!(item["minimumAvailability"], "released");
    assert_eq!(item["qualityProfileId"], 5);
    assert!(all["movies"]["matches"][1]["monitored"].is_null());
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    let state = axum::extract::State(c);
    let Json(full) = crate::radarr_catalog::radarr_movies(state).await.unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert_eq!(full["movies"][0]["relativePath"], "private");
    assert_eq!(full["movies"][0]["videoCodec"], "AV1");
    task.abort();
}

#[tokio::test]
async fn seerr_fallback_checks_scope_before_http_and_keeps_remakes() {
    use axum::{routing::get, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = Router::new()
        .route("/api/v3/movie", get(|| async { Json(json!([])) }))
        .route(
            "/api/v1/search",
            get(move |axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
                count.fetch_add(1, Ordering::SeqCst);
                if params.get("page").map(String::as_str) == Some("2") {
                    return Json(json!({"page":2,"totalPages":2,"results":[{"id":9,"mediaType":"movie","title":"Other edition"}]}));
                }
                Json(json!({"page":1,"totalPages":2,"results":[
                    {"id":1,"mediaType":"movie","title":"Other"},
                    {"id":2,"mediaType":"movie","title":"L’Été","releaseDate":"2001-01-01"},
                    {"id":3,"mediaType":"movie","title":"Summer","originalTitle":"L-Ete",
                        "releaseDate":"2021-01-01"},
                    {"id":4,"mediaType":"tv","name":"L-Ete"},
                    {"id":3,"mediaType":"movie","title":"L-Ete","private":"hidden"}
                ]}))
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    *c.settings.write().await = Some(settings.clone());
    *c.seerr.write().await = Some(settings);
    let invoke = |scopes, page| {
        dispatch::dispatch(
            c.clone(),
            GrantedScopes(scopes),
            GrantedOrigin("test".into()),
            crate::gateway::auth::GrantedCredential::for_test("test-only"),
            json!({"method":"tools/call","params":{"name":"vision_search_media",
                "arguments":{"query":"l ete","mediaType":"movie","searchSeerr":true,"seerrPage":page}}}),
            json!(1),
        )
    };
    let Json(denied) = invoke(vec!["libraries".into()], 2).await.unwrap();
    assert_eq!(denied["error"]["message"], "Seerr permission required");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let scopes = vec!["libraries".into(), "requests".into()];
    let Json(ok) = invoke(scopes.clone(), 1).await.unwrap();
    let raw = ok["result"]["content"][0]["text"].as_str().unwrap();
    let output: Value = serde_json::from_str(raw).unwrap();
    let result = &output["seerr"];
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(result["matches"].as_array().unwrap().len(), 3);
    assert_eq!(result["matches"][0]["tmdbId"], 2);
    assert_eq!(result["matches"][1]["tmdbId"], 3);
    assert_eq!(result["matches"][1]["title"], "Summer");
    assert_eq!(result["matches"][1]["originalTitle"], "L-Ete");
    assert_eq!(result["multipleExactTitlesOnPage"], true);
    assert_eq!(result["identityVerified"], false);
    assert_eq!(result["totalPages"], 2);
    assert_eq!(result["nextPage"], 2);
    assert!(!raw.contains("hidden"));
    let Json(second) = invoke(scopes, 2).await.unwrap();
    let raw = second["result"]["content"][0]["text"].as_str().unwrap();
    let output: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(output["seerr"]["matches"][0]["tmdbId"], 9);
    assert_eq!(output["seerr"]["page"], 2);
    assert!(output["seerr"]["nextPage"].is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    task.abort();
}

#[tokio::test]
async fn series_fallback_ranks_original_name_for_the_requested_year() {
    use axum::{routing::get, Router};

    let app = Router::new()
        .route("/api/v3/series", get(|| async { Json(json!([])) }))
        .route(
            "/api/v1/search",
            get(|| async {
                Json(json!({"page":1,"totalPages":1,"results":[
                    {"id":1,"mediaType":"tv","name":"Other","firstAirDate":"2021-01-01"},
                    {"id":2,"mediaType":"tv","name":"Cloud","firstAirDate":"2001-01-01"},
                    {"id":3,"mediaType":"tv","name":"Nuage","originalName":"Cloud",
                        "firstAirDate":"2021-01-01"}
                ]}))
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    *c.sonarr.write().await = Some(settings.clone());
    *c.seerr.write().await = Some(settings);
    let args = serde_json::from_value(json!({
        "query":"Cloud","mediaType":"series","year":2021,"searchSeerr":true
    }))
    .unwrap();
    let result = search_media(c, args).await;
    let matches = result["seerr"]["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0]["tmdbId"], 3);
    assert_eq!(matches[0]["originalTitle"], "Cloud");
    assert_eq!(matches[0]["title"], "Nuage");
    task.abort();
}

#[test]
fn partial_sort_matches_stable_order_across_page_boundaries() {
    let rows: Vec<_> = (0..83)
        .rev()
        .map(|n| json!({"title":"Sample","id":n%13,"year":1900+n}))
        .collect();
    let data = json!({"movies":rows});
    let mut expected = rows;
    expected.sort_by_key(|row| row["id"].as_u64());
    let mut years = Vec::new();
    for offset in [0, 20, 40, 60, 80, 100] {
        let page = search_projection(&data, "movies", "Sample", offset, None, None);
        assert_eq!(page["total"], 83);
        for item in page["matches"].as_array().unwrap() {
            years.push(item["year"].clone());
        }
    }
    let ordered: Vec<_> = expected.iter().map(|row| row["year"].clone()).collect();
    assert_eq!(years, ordered);
}

#[tokio::test]
async fn late_details_are_not_projected_as_empty_results() {
    let deadline = tokio::time::Instant::now();
    let result = bounded_details(deadline, std::future::pending()).await;
    assert_eq!(result["reason"], "timeout");
    assert_eq!(result["availability"], "unavailable");
    assert!(result.get("matches").is_none());
}
