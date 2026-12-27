use super::*;

#[test]
fn conflicting_provider_rows_cannot_reintroduce_requested_media() {
    let items = [
        json!({"mediaType":"movie","id":43,"title":"Unknown first"}),
        json!({"mediaType":"movie","id":43,"title":"Requested later","mediaInfo":{"status":3}}),
        json!({"mediaType":"movie","id":44,"title":"Eligible"}),
        json!({"mediaType":"tv","id":43,"name":"Different namespace"}),
    ];
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 2);
    assert_eq!(result[0]["id"], 44);
    assert_eq!(result[1]["mediaType"], "tv");
}

#[test]
fn similar_candidates_keep_observed_provenance() {
    let items = [
        json!({"mediaType":"movie","id":43,"title":"Related","discoverySeed":12}),
        json!({"mediaType":"movie","id":43,"title":"Trending"}),
    ];
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["reason"], "observed_media_similarity");
    assert_eq!(result[0]["discoverySeed"], 12);
}

#[test]
fn candidates_preserve_valid_genres_and_anime_origin() {
    let input = [json!({"mediaType":"tv","id":123,"name":"Animation",
            "genreIds":[16,18],"originCountry":["JP"],"originalLanguage":"ja"})];
    let result = candidates(&input, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["genreIds"], json!([16, 18]));
    assert_eq!(result[0]["originCountry"], json!(["JP"]));
    assert_eq!(profile::tv_category(&result[0]), "anime");
}

#[test]
fn anime_candidates_keep_declarative_metadata() {
    let items = [json!({"mediaType":"tv","id":43,"name":"Anime",
            "genreIds":[16,18],"originCountry":["JP"],"originalLanguage":"ja"})];
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(profile::tv_category(&result[0]), "anime");
    assert_eq!(result[0]["genreIds"], json!([16, 18]));
}

#[test]
fn canonical_exclusions_cover_both_media_types_without_collision() {
    let input = [
        json!({"mediaType":"movie","id":51,"title":"Film"}),
        json!({"mediaType":"tv","id":51,"name":"Série"}),
        json!({"mediaType":"tv","id":52,"name":"Nouveauté"}),
    ];
    let result = candidates(&input, &BTreeSet::from([51]), &BTreeSet::from([51]));
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["id"], 52);
}

#[test]
fn anime_metadata_is_not_inferred_without_provider_evidence() {
    let input = [
        json!({"mediaType":"tv","id":101,"name":"Japan only","originCountry":["JP"]}),
        json!({"mediaType":"tv","id":102,"name":"Animation only","genreIds":[16]}),
    ];
    let result = candidates(&input, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|item| profile::tv_category(item) == "tv"));
}

#[test]
fn large_pools_keep_anime_as_a_distinct_category() {
    let mut items: Vec<Value> = (1..=60)
        .map(|id| json!({"mediaType":"movie","id":id,"title":"Film"}))
        .collect();
    items.extend((101..=160).map(|id| json!({"mediaType":"tv","id":id,"name":"Série"})));
    items.push(json!({"mediaType":"tv","id":300,"name":"Anime",
            "genreIds":[16],"originCountry":["JP"]}));
    let results = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(results.len(), MAX_CANDIDATES);
    assert!(results
        .iter()
        .any(|item| profile::tv_category(item) == "anime"));
    assert!(results
        .iter()
        .any(|item| profile::tv_category(item) == "tv"));
    assert!(results.iter().any(|item| item["mediaType"] == "movie"));
}

#[test]
fn large_movie_pool_does_not_hide_series() {
    let mut items: Vec<Value> = (1..=60)
        .map(|id| json!({"mediaType":"movie","id":id,"title":"Film"}))
        .collect();
    items.push(json!({"mediaType":"tv","id":99,"name":"Series"}));
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), MAX_CANDIDATES);
    assert!(result.iter().any(|item| item["mediaType"] == "tv"));
}

#[test]
fn trends_exclude_known_status_and_duplicate_identity() {
    let items = [
        json!({"mediaType":"movie","id":7,"title":"Film","mediaInfo":{"status":5}}),
        json!({"mediaType":"tv","id":7,"name":"Series"}),
        json!({"mediaType":"tv","id":7,"name":"Series"}),
        json!({"mediaType":"movie","id":8,"title":"Other","mediaInfo":{"status4k":2}}),
        json!({"mediaType":"person","id":9,"name":"Person"}),
    ];
    let result = candidates(&items, &BTreeSet::from([7]), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["mediaType"], "tv");
    assert_eq!(result[0]["availability"], "unknown");
}

#[test]
fn independent_similarity_seeds_outrank_duplicate_rows() {
    let input = [
        json!({"mediaType":"movie","id":1,"title":"One","discoverySeed":10}),
        json!({"mediaType":"movie","id":1,"title":"One","discoverySeed":10}),
        json!({"mediaType":"movie","id":2,"title":"Two","discoverySeed":10}),
        json!({"mediaType":"movie","id":2,"title":"Two","discoverySeed":20}),
    ];
    let result = candidates(&input, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 2);
    assert_eq!(result[0]["id"], 2);
}

#[test]
fn observed_collection_is_explicit_and_survives_trending_duplicate() {
    let input = [
        json!({"mediaType":"movie","id":9,"title":"Collection companion","discoverySeed":2,"discoverySource":"collection"}),
        json!({"mediaType":"movie","id":9,"title":"Trending duplicate"}),
        json!({"mediaType":"movie","id":10,"title":"Unrelated trend"}),
    ];
    let result = candidates(&input, &BTreeSet::new(), &BTreeSet::new());
    let collection = result.iter().find(|item| item["id"] == 9).unwrap();
    assert_eq!(collection["reason"], "observed_collection");
    assert_eq!(collection["discoverySeed"], 2);
    assert_eq!(collection["discoverySource"], "collection");
    assert_eq!(result.iter().filter(|item| item["id"] == 9).count(), 1);
}

#[test]
fn known_collection_film_stays_excluded() {
    let input = [
        json!({"mediaType":"movie","id":9,"title":"Already owned","discoverySeed":2,"discoverySource":"collection"}),
        json!({"mediaType":"movie","id":10,"title":"Potential sequel","discoverySeed":2,"discoverySource":"collection"}),
    ];
    let result = candidates(&input, &BTreeSet::from([9]), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["id"], 10);
}

#[test]
fn duplicate_trending_row_keeps_observed_anime_metadata() {
    let items = [
        json!({"mediaType":"tv","id":123,"name":"Trend without anime classification"}),
        json!({"mediaType":"tv","id":123,"name":"Observed anime",
            "genreIds":[16,18],"originCountry":["JP"],"originalLanguage":"ja","discoverySeed":44}),
    ];
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["reason"], "observed_media_similarity");
    assert_eq!(result[0]["genreIds"], json!([16, 18]));
    assert_eq!(profile::tv_category(&result[0]), "anime");
}

#[test]
fn duplicate_collection_preserves_provenance_after_generic_row() {
    let items = [
        json!({"mediaType":"movie","id":13,"title":"Popular item"}),
        json!({"mediaType":"movie","id":13,"title":"Collection item","discoverySeed":7,
            "discoverySource":"collection","genreIds":[12]}),
    ];
    let result = candidates(&items, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["reason"], "observed_collection");
    assert_eq!(result[0]["genreIds"], json!([12]));
}

#[test]
fn duplicate_provider_rows_merge_distinct_genres_and_origin_countries() {
    let rows = [
        json!({"mediaType":"tv","id":200,"name":"Show","genreIds":[16],"originCountry":["US"]}),
        json!({"mediaType":"tv","id":200,"name":"Show","genreIds":[18,16],"originCountry":["JP"],"originalLanguage":"ja"}),
    ];
    let results = candidates(&rows, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["genreIds"], json!([16, 18]));
    assert_eq!(results[0]["originCountry"], json!(["US", "JP"]));
    assert_eq!(profile::tv_category(&results[0]), "anime");
}
#[test]
fn observed_similarity_outranks_unrelated_trends_inside_each_category() {
    let input = [
        json!({"mediaType":"movie","id":1,"title":"Trending A"}),
        json!({"mediaType":"movie","id":2,"title":"Trending B"}),
        json!({"mediaType":"movie","id":3,"title":"Observed","discoverySeed":71}),
        json!({"mediaType":"tv","id":10,"name":"Trending show"}),
        json!({"mediaType":"tv","id":11,"name":"Observed show","discoverySeed":72}),
        json!({"mediaType":"tv","id":12,"name":"Anime","genreIds":[16],
            "originCountry":["JP"],"discoverySeed":73}),
    ];
    let result = candidates(&input, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(result[0]["id"], 3);
    assert_eq!(result[1]["id"], 11);
    assert_eq!(result[2]["id"], 12);
    assert_eq!(result[0]["reason"], "observed_media_similarity");
    assert_eq!(result[3]["reason"], "provider_trending");
}

#[tokio::test]
async fn recommendation_wave_preserves_order_and_isolates_failed_seed() {
    use axum::{routing::get, Router};
    use std::sync::Arc;
    use tokio::sync::Barrier;
    use tokio::time::{Duration, Instant};

    let barrier = Arc::new(Barrier::new(3));
    let app = Router::new().route(
        "/api/v1/movie/:id/recommendations",
        get(move |Path(id): Path<u64>| {
            let barrier = barrier.clone();
            async move {
                barrier.wait().await;
                if id == 2 {
                    return Json(json!({"error":"private"}));
                }
                let row = json!({"id":id+10,"mediaType":"movie"});
                Json(json!({"page":1,"totalPages":1,"results":[row]}))
            }
        }),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let config = crate::router_tests::test_state(&std::env::temp_dir());
    let client = ArrClient::new(&settings, config.network_policy)
        .await
        .unwrap();
    let seeds = [("movie", 1), ("movie", 2), ("movie", 3)];
    let deadline = Instant::now() + Duration::from_secs(3);
    let (items, completed) = reads::related(&client, &seeds, deadline).await;
    task.abort();
    assert_eq!(completed, 2);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["discoverySeed"], 1);
    assert_eq!(items[1]["discoverySeed"], 3);
    assert!(!json!(items).to_string().contains("private"));
}

#[tokio::test]
async fn stalled_trend_page_keeps_completed_results() {
    use axum::{routing::get, Router};
    use tokio::time::{Duration, Instant};

    let app = Router::new().route(
        "/api/v1/discover/trending",
        get(|uri: axum::http::Uri| async move {
            if uri.query() == Some("page=1") {
                Json(json!({"page":1,"totalPages":2,"results":[{"id":42}]}))
            } else {
                std::future::pending().await
            }
        }),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let config = crate::router_tests::test_state(&std::env::temp_dir());
    let client = ArrClient::new(&settings, config.network_policy)
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let (items, pages, complete) = reads::pages(&client, false, deadline).await;
    task.abort();
    assert!(!complete);
    assert_eq!(pages, 1);
    assert_eq!(items, vec![json!({"id":42})]);
}
