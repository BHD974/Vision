//! Collection fixtures for the live owner and scope scenario.
use super::*;

pub(super) fn provider() -> Router {
    Router::new()
        .route(
            "/library/metadata/400",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                    "Metadata":[{"ratingKey":400,"type":"collection","childCount":51}]}}))
            }),
        )
        .route(
            "/library/metadata/400/children",
            get(|Query(query): Query<HashMap<String, String>>| async move {
                let offset = query["X-Plex-Container-Start"].parse::<u64>().unwrap();
                let rows = (offset..51.min(offset + 50))
                    .map(|i| {
                        let mut row =
                            json!({"ratingKey":500+i,"type":"movie","parentRatingKey":99});
                        if i < 50 {
                            row["viewCount"] = json!(i % 2);
                        }
                        row
                    })
                    .collect::<Vec<_>>();
                Json(
                    json!({"MediaContainer":{"size":rows.len(),"librarySectionID":7,
                    "offset":offset,"totalSize":51,"Metadata":rows}}),
                )
            }),
        )
}

pub(super) async fn verify(client: &reqwest::Client, base: &str, path: &str, keys: &[String]) {
    use crate::gateway::test_tools::invoke;
    let tool = "vision_plex_watch_status";
    let args = json!({"section":7,"collectionRatingKey":400});
    let (code, result) = invoke(client, base, path, &keys[0], tool, args.clone()).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(result["ownerTokenVerified"], true);
    assert_eq!(result["selectedAccountVerified"], true);
    assert_eq!(result["membersComplete"], true);
    assert_eq!(result["flagsComplete"], false);
    assert_eq!(result["watched"], 25);
    assert_eq!(result["unwatched"], 25);
    assert_eq!(result["unknown"], 1);
    assert_eq!(result["providerRequests"], 11);
    for key in &keys[1..] {
        let (_, denied) = invoke(client, base, path, key, tool, args.clone()).await;
        assert!(!denied.to_string().contains("watchStatus"));
        assert_ne!(denied["ownerTokenVerified"], true);
    }
}
