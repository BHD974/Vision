//! Read-only Seerr fallback after a confirmed empty local search.
use super::*;

fn eligible(local: &Value) -> bool {
    local["availability"] == "confirmed"
        && (local["total"] == 0 || local["subtitleHintsOnly"] == true)
}

fn project(value: &Value, kind: &str, year: Option<u64>, query: &str) -> Value {
    let Some(items) = value["results"].as_array() else {
        return unavailable("invalidResponse");
    };
    let words = title_words(query);
    let mut ids = std::collections::HashSet::new();
    let mut duplicates = std::collections::HashSet::new();
    for row in items.iter().filter(|item| item["mediaType"] == kind) {
        if let Some(id) = row["id"].as_u64().filter(|id| *id > 0) {
            if !ids.insert(id) {
                duplicates.insert(id);
            }
        }
    }
    let mut ranked: Vec<_> = items
        .iter()
        .filter(|item| item["mediaType"] == kind)
        .filter(|item| {
            year.is_none_or(|year| {
                item["date"]
                    .as_str()
                    .and_then(|date| date.get(..4))
                    .and_then(|date| date.parse::<u64>().ok())
                    == Some(year)
            })
        })
        .map(|item| {
            let exact = !words.is_empty()
                && ["title", "originalTitle"]
                    .iter()
                    .filter_map(|key| item[*key].as_str())
                    .any(|title| title_words(title) == words);
            (exact, item)
        })
        .collect();
    ranked.sort_by_key(|(exact, _)| !exact);
    let mut seen = std::collections::HashSet::new();
    ranked.retain(|(_, item)| {
        let id = item["id"].as_u64().unwrap_or_default();
        id == 0 || seen.insert(id)
    });
    let exact_count = ranked.iter().take_while(|(exact, _)| *exact).count();
    let matched_candidates = ranked.len();
    let truncated = matched_candidates > 20;
    let matches: Vec<Value> = ranked
        .into_iter()
        .take(20)
        .map(|(exact, item)| {
            let overview: Option<String> = item["overview"]
                .as_str()
                .map(|text| text.chars().take(500).collect());
            let id = item["id"].as_u64().filter(|id| *id > 0);
            let ambiguous = id.is_some_and(|id| duplicates.contains(&id));
            json!({"tmdbId":id,"duplicateIdentity":ambiguous,
                "requiresSelection":true,"requestVerified":false,"title":item["title"],"date":item["date"],
                "originalTitle":item["originalTitle"],"overview":overview,"mediaType":kind,"mediaStatus":if ambiguous {None} else {item["status"].as_u64()},
                "mediaStatus4k":if ambiguous {None} else {item["status4k"].as_u64()},"localFileVerified":false,
                "normalizedTitleMatch":exact})
        })
        .collect();
    let page = value["page"].as_u64();
    let total_pages = value["totalPages"].as_u64();
    let has_more = page.zip(total_pages).map(|(page, total)| page < total);
    let out_of_range = page
        .zip(total_pages)
        .map(|(page, total)| page > total.max(1));
    let next_page = page
        .filter(|page| has_more == Some(true) && *page < u64::from(crate::seerr::MAX_PAGE))
        .map(|page| page + 1);
    json!({"availability":"confirmed","matchedCandidatesOnPage":matched_candidates,
        "returnedCandidates":matches.len(),"filteredTotalResults":null,"filteredTotalVerified":false,
        "matches":matches,"page":value["page"],
        "totalPages":value["totalPages"],"coverage":if page == Some(1) {"firstPageOnly"} else {"singlePageOnly"},
        "hasMore":has_more,"nextPage":next_page,"pageLimitReached":has_more == Some(true) && next_page.is_none(),
        "pageOutOfRange":out_of_range,"totalResults":value["totalResults"],"totalResultsScope":"providerUnfiltered",
        "snapshotStable":false,
        "exactTitleCountOnPage":exact_count,"multipleExactTitlesOnPage":exact_count > 1,
        "matchesTruncated":truncated,"identityVerified":false,"absenceProven":false,"readOnly":true})
}

fn unavailable(reason: impl serde::Serialize) -> Value {
    json!({"availability":"unavailable","matches":[],"reason":reason,"readOnly":true})
}

pub(super) async fn search(c: Shared, args: &SearchArgs, result: &Value) -> Value {
    let (key, kind) = match args.media_type {
        Some(MediaType::Movie) => ("movies", "movie"),
        Some(MediaType::Series) => ("series", "tv"),
        None => return json!({"availability":"notRequested"}),
    };
    if !eligible(&result[key]) {
        return json!({"availability":"notNeededOrLocalUnknown"});
    }
    let query_text = normalize_title(args.query.trim());
    if args.genre.is_some() || external_query(&query_text).is_some() {
        return json!({"availability":"unsupportedFilter"});
    }
    let Ok(query) = serde_json::from_value::<crate::seerr::SearchQuery>(
        json!({"query":args.query,"page":args.seerr_page.unwrap_or(1)}),
    ) else {
        return unavailable("invalidArguments");
    };
    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::seerr::search_detailed(c, query),
    )
    .await
    {
        Ok(Ok(Json(value))) => project(&value, kind, args.year, &args.query),
        Ok(Err((reason, (_, Json(body))))) => {
            let mut result = unavailable(reason);
            if let Some(diagnostic) = body.get("diagnostic") {
                result["diagnostic"] = diagnostic.clone();
            }
            result
        }
        Err(_) => unavailable("timeout"),
    }
}

#[cfg(test)]
#[test]
fn fallback_requires_confirmed_empty_local_catalog() {
    assert!(eligible(&json!({"availability":"confirmed","total":0})));
    assert!(!eligible(&json!({"availability":"unavailable"})));
    assert!(!eligible(&json!({"availability":"confirmed","total":1})));
}

#[cfg(test)]
#[test]
fn fallback_projects_only_matching_type_and_year() {
    let value = json!({"page":1,"totalPages":2,"results":[
        {"id":1,"mediaType":"movie","title":"Example","date":"2020-01-01","private":"hidden"},
        {"id":2,"mediaType":"tv","date":"2020-01-01"},
        {"id":3,"mediaType":"movie","date":"2021-01-01"}
    ]});
    let result = project(&value, "movie", Some(2020), "Example");
    assert_eq!(result["matches"].as_array().unwrap().len(), 1);
    assert_eq!(result["matches"][0]["tmdbId"], 1);
    assert_eq!(result["absenceProven"], false);
    assert_eq!(result["nextPage"], 2);
    assert!(!result.to_string().contains("hidden"));
}

#[cfg(test)]
#[test]
fn fallback_reports_invalid_response_without_claiming_absence() {
    let result = project(&json!({}), "movie", None, "Example");
    assert_eq!(result["availability"], "unavailable");
    assert_eq!(result["reason"], "invalidResponse");
    assert_eq!(result["matches"], json!([]));
}

#[cfg(test)]
#[test]
fn subtitles_are_not_external_identity_filters() {
    assert!(external_query("example: a new chapter").is_none());
    assert_eq!(external_query("tmdb:42"), Some(("tmdbId", "42")));
    assert_eq!(external_query("imdb:tt123"), Some(("imdbId", "tt123")));
}

#[cfg(test)]
#[test]
fn exact_titles_precede_the_limit_without_merging_remakes() {
    let mut items: Vec<_> = (1..=20)
        .map(|id| json!({"id":id,"mediaType":"movie","title":"Other"}))
        .collect();
    items.extend([
        json!({"id":1,"mediaType":"movie","title":"L’Été","date":"2001-01-01"}),
        json!({"id":21,"mediaType":"movie","title":"L-Ete","date":"2021-01-01"}),
    ]);
    let value = json!({"results":items});
    let result = project(&value, "movie", None, "l ete");
    assert_eq!(result["matchesTruncated"], true);
    assert_eq!(result["multipleExactTitlesOnPage"], true);
    assert_eq!(result["identityVerified"], false);
    let matches = result["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 20);
    assert_eq!(result["matchedCandidatesOnPage"], 21);
    assert_eq!(result["returnedCandidates"], 20);
    assert!(result["filteredTotalResults"].is_null());
    assert_eq!(matches[0]["tmdbId"], 1);
    assert_eq!(matches[0]["normalizedTitleMatch"], true);
    assert_eq!(matches[1]["tmdbId"], 21);
    assert_eq!(matches[2]["tmdbId"], 2);
    assert_eq!(matches[2]["normalizedTitleMatch"], false);

    let filtered = project(&value, "movie", Some(2021), "l ete");
    assert_eq!(filtered["matches"][0]["tmdbId"], 21);
    assert_eq!(filtered["multipleExactTitlesOnPage"], false);
    assert_eq!(filtered["matchesTruncated"], false);
}

#[cfg(test)]
#[test]
fn missing_ids_and_empty_title_words_do_not_establish_identity() {
    let value = json!({"results":[
        {"mediaType":"tv","title":"..."},
        {"mediaType":"tv","title":"!"},
        {"mediaType":"tv","id":0},
        {"mediaType":"tv","id":0}
    ]});
    let result = project(&value, "tv", None, "...");
    assert_eq!(result["matches"].as_array().unwrap().len(), 4);
    assert_eq!(result["exactTitleCountOnPage"], 0);
    assert_eq!(result["absenceProven"], false);
}

#[cfg(test)]
#[test]
fn conflicting_seerr_identities_cannot_supply_availability() {
    let value = json!({"results":[
        {"id":4,"mediaType":"movie","title":"A","date":"2020","status":5},
        {"id":4,"mediaType":"movie","title":"B","date":"2019","status":2},
        {"id":5,"mediaType":"movie","title":"A","date":"2020","status":3},
        {"id":5,"mediaType":"tv","title":"A","date":"2020","status":5}
    ]});
    let result = project(&value, "movie", Some(2020), "A");
    assert_eq!(result["matches"][0]["duplicateIdentity"], true);
    assert!(result["matches"][0]["mediaStatus"].is_null());
    assert_eq!(result["matches"][1]["mediaStatus"], 3);
}

#[cfg(test)]
#[test]
fn second_page_keeps_identity_and_never_proves_catalog_absence() {
    let value = json!({"page":2,"totalPages":2,"results":[
        {"id":22,"mediaType":"tv","title":"Été en ville","originalTitle":"City Summer"},
        {"id":23,"mediaType":"movie","title":"City Summer"}
    ]});
    for query in ["Été en ville", "City Summer"] {
        let page = project(&value, "tv", None, query);
        assert_eq!(page["page"], 2);
        assert_eq!(page["coverage"], "singlePageOnly");
        assert_eq!(page["matches"][0]["tmdbId"], 22);
        assert_eq!(page["matches"][0]["normalizedTitleMatch"], true);
        assert_eq!(page["hasMore"], false);
        assert!(page["nextPage"].is_null());
        assert_eq!(page["absenceProven"], false);
    }
}

#[cfg(test)]
#[test]
fn paging_distinguishes_empty_filtered_pages_and_provider_limits() {
    let page = project(
        &json!({"page":1,"totalPages":3,"totalResults":42,"results":[]}),
        "movie",
        None,
        "Example title",
    );
    assert_eq!(page["coverage"], "firstPageOnly");
    assert_eq!(page["totalResults"], 42);
    assert_eq!(page["totalResultsScope"], "providerUnfiltered");
    assert_eq!(page["nextPage"], 2);
    assert_eq!(page["pageOutOfRange"], false);
    let beyond = project(
        &json!({"page":4,"totalPages":3,"results":[]}),
        "movie",
        None,
        "Example title",
    );
    assert_eq!(beyond["coverage"], "singlePageOnly");
    assert_eq!(beyond["pageOutOfRange"], true);
    assert!(beyond["nextPage"].is_null());
    assert!(beyond["totalResults"].is_null());
    assert_eq!(beyond["absenceProven"], false);
    let limit = crate::seerr::MAX_PAGE;
    let bounded = project(
        &json!({"page":limit,"totalPages":limit+1,"results":[]}),
        "tv",
        None,
        "Example title",
    );
    assert_eq!(bounded["hasMore"], true);
    assert_eq!(bounded["pageLimitReached"], true);
    assert!(bounded["nextPage"].is_null());
}

#[cfg(test)]
#[test]
fn filtered_page_counts_never_become_provider_wide_match_totals() {
    let value = json!({"page":2,"totalPages":3,"totalResults":42,"results":[
        {"id":1,"mediaType":"movie","title":"Example","date":"2020"},
        {"id":2,"mediaType":"movie","title":"Example","date":"2021"},
        {"id":3,"mediaType":"tv","title":"Example","date":"2020"},
        {"id":1,"mediaType":"movie","title":"Example","date":"2020"}
    ]});
    let result = project(&value, "movie", Some(2020), "Example");
    assert_eq!(result["totalResults"], 42);
    assert_eq!(result["totalResultsScope"], "providerUnfiltered");
    assert_eq!(result["matchedCandidatesOnPage"], 1);
    assert_eq!(result["returnedCandidates"], 1);
    assert!(result["filteredTotalResults"].is_null());
    assert_eq!(result["filteredTotalVerified"], false);
    assert_eq!(result["nextPage"], 3);
    let empty = project(&value, "movie", Some(1999), "Example");
    assert_eq!(empty["matchedCandidatesOnPage"], 0);
    assert_eq!(empty["returnedCandidates"], 0);
    assert!(empty["filteredTotalResults"].is_null());
    assert_eq!(empty["nextPage"], 3);
    assert_eq!(empty["absenceProven"], false);
}
