//! Read-only canonical ID comparison, without extrapolating global collection completeness.
use super::*;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Movie,
    Series,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    media_type: Kind,
    title: String,
    external_id: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompareArgs {
    items: Vec<Entry>,
    #[serde(default)]
    page: u64,
    #[serde(default)]
    library_offset: usize,
}

pub(super) fn parse(value: Value) -> Option<CompareArgs> {
    let args: CompareArgs = serde_json::from_value(value).ok()?;
    if args.items.is_empty()
        || args.items.len() > 40
        || args.page >= 500
        || args.library_offset > 10_000
    {
        return None;
    }
    let mut identities = HashSet::new();
    for item in &args.items {
        if item.external_id == 0
            || item.title.trim().is_empty()
            || item.title.chars().count() > 180
            || item.title.chars().any(char::is_control)
        {
            return None;
        }
        let kind = match item.media_type {
            Kind::Movie => "movie",
            Kind::Series => "series",
        };
        if !identities.insert((kind, item.external_id)) {
            return None;
        }
    }
    Some(args)
}

fn project(args: &CompareArgs, radarr: Option<&Value>, sonarr: Option<&Value>) -> Value {
    let movies = radarr.and_then(|catalog| catalog["movies"].as_array());
    let series = sonarr.and_then(|catalog| catalog["series"].as_array());
    let mut results = Vec::new();
    for entry in &args.items {
        let (source, id_type, list) = match entry.media_type {
            Kind::Movie => ("radarr", "tmdbId", movies),
            Kind::Series => ("sonarr", "tvdbId", series),
        };
        let matching = list.and_then(|list| {
            list.iter()
                .find(|item| item[id_type].as_u64() == Some(entry.external_id))
        });
        let (status, title) = match (list, matching, entry.media_type) {
            (None, _, _) => ("sourceUnavailable", None),
            (Some(_), None, Kind::Movie) => ("notTrackedInRadarr", None),
            (Some(_), None, Kind::Series) => ("notTrackedInSonarr", None),
            (_, Some(item), Kind::Movie) => (
                match item["hasFile"].as_bool() {
                    Some(true) => "filePresentInRadarr",
                    Some(false) => "trackedWithoutFileInRadarr",
                    None => "fileStatusUnknownInRadarr",
                },
                item["title"].as_str(),
            ),
            (_, Some(item), Kind::Series) => ("trackedInSonarr", item["title"].as_str()),
        };
        results.push(json!({
            "mediaType":match entry.media_type {Kind::Movie=>"movie",Kind::Series=>"series"},
            "requestedTitle":entry.title,
            "externalId":entry.external_id,
            "idSystem":if source=="radarr" {"tmdb"} else {"tvdb"},
            "catalogue":source,
            "status":status,
            "localTitle":title,
            "idVerifiedByVision":false
        }));
    }
    json!({
        "readOnly":true,
        "availability":if movies.is_some() && series.is_some() {"confirmed"} else if movies.is_some() || series.is_some() {"partial"} else {"unavailable"},
        "results":results,
        "catalogCoverage":{
            "radarr":if movies.is_some() {"confirmed"} else {"unavailable"},
            "sonarr":if series.is_some() {"confirmed"} else {"unavailable"}
        },
        "caveat":"Only Radarr and Sonarr catalogues were checked; results do not prove absence from Plex, Jellyfin or Quven. Caller-supplied external IDs are not independently validated.",
        "globalLibraryCompleteness":false
    })
}

// Positive matches only: a bounded inventory sample cannot establish absence.
async fn plex_matches(c: Shared, args: &CompareArgs) -> Value {
    let Ok(Json(overview)) = crate::plex::overview(State(c.clone())).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let Some(libraries) = overview["libraries"].as_array() else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let mut matches = Vec::new();
    let mut pages = 0;
    for library in libraries.iter().skip(args.library_offset).take(8) {
        if pages >= 8 {
            break;
        }
        let Some(kind) = library["type"].as_str() else {
            continue;
        };
        if !matches!(kind, "movie" | "show") {
            continue;
        }
        let Some(id) = library["id"].as_str().and_then(|id| id.parse::<u64>().ok()) else {
            continue;
        };
        pages += 1;
        let Ok(Json(page)) =
            crate::plex::library_inventory(State(c.clone()), Path((id, args.page * 50))).await
        else {
            continue;
        };
        if let Some(items) = page["items"].as_array() {
            for entry in &args.items {
                let (media_type, prefix) = match entry.media_type {
                    Kind::Movie => ("movie", "tmdb"),
                    Kind::Series => ("show", "tvdb"),
                };
                let guid = format!("{prefix}://{}", entry.external_id);
                if items.iter().any(|item| {
                    item["type"] == media_type
                        && item["externalIds"]
                            .as_array()
                            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(&guid)))
                }) {
                    matches.push(json!({"externalId":entry.external_id,"idSystem":prefix,
                        "libraryId":id,"status":"listedInPlex"}));
                }
            }
        }
    }
    json!({"availability":"partial","matches":matches,"pagesAttempted":pages,
        "coverage":"selectedPageOfUpToEightLibraries","page":args.page,"libraryOffset":args.library_offset,"absenceEstablished":false})
}

async fn quven_matches(c: Shared, args: &CompareArgs) -> Value {
    let Ok(Json(libraries)) = crate::quven::libraries(State(c.clone())).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let Ok(libraries) = serde_json::to_value(libraries) else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let mut matches = Vec::new();
    let mut pages = 0;
    for library in libraries["items"]
        .as_array()
        .into_iter()
        .flatten()
        .skip(args.library_offset)
        .take(8)
    {
        let Some(id) = library["id"].as_str() else {
            continue;
        };
        for (kind, field, prefix) in [("movie", "tmdbId", "tmdb"), ("show", "tvdbId", "tvdb")] {
            pages += 1;
            let Ok(Json(page)) = crate::quven::inventory::list(
                State(c.clone()),
                Path((id.to_owned(), kind.to_owned(), args.page + 1)),
            )
            .await
            else {
                continue;
            };
            let Ok(page) = serde_json::to_value(page) else {
                continue;
            };
            for entry in &args.items {
                if !matches!(
                    (entry.media_type, kind),
                    (Kind::Movie, "movie") | (Kind::Series, "show")
                ) {
                    continue;
                }
                if page["items"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .any(|item| item[field].as_u64() == Some(entry.external_id))
                }) {
                    matches.push(json!({"externalId":entry.external_id,"idSystem":prefix,
                        "libraryId":id,"status":"listedInQuven"}));
                }
            }
        }
    }
    json!({"availability":"partial","matches":matches,"pagesAttempted":pages,
        "coverage":"selectedPagePerKindOfUpToEightLibraries","page":args.page,"libraryOffset":args.library_offset,"absenceEstablished":false})
}

async fn jellyfin_matches(c: Shared, args: &CompareArgs) -> Value {
    let Ok(page) = crate::jellyfin::comparison_inventory(&c, args.page * 100).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let mut matches = Vec::new();
    for entry in &args.items {
        let (kind, field, prefix) = match entry.media_type {
            Kind::Movie => ("Movie", "Tmdb", "tmdb"),
            Kind::Series => ("Series", "Tvdb", "tvdb"),
        };
        if page["Items"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item["Type"] == kind
                    && item["ProviderIds"][field]
                        .as_str()
                        .and_then(|id| id.parse::<u64>().ok())
                        == Some(entry.external_id)
            })
        }) {
            matches.push(json!({"externalId":entry.external_id,"idSystem":prefix,
                "status":"listedInJellyfin"}));
        }
    }
    json!({"availability":"partial","matches":matches,
        "coverage":"selectedHundredItems","page":args.page,"total":page["TotalRecordCount"],"absenceEstablished":false})
}

pub(super) async fn catalog_compare(c: Shared, args: CompareArgs) -> Value {
    let (radarr, sonarr, plex, quven, jellyfin) = tokio::join!(
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            crate::radarr_catalog::radarr_movies(State(c.clone()))
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            crate::sonarr_catalog::sonarr_series(State(c.clone()))
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            plex_matches(c.clone(), &args)
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            quven_matches(c.clone(), &args)
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            jellyfin_matches(c, &args)
        )
    );
    let radarr = match radarr {
        Ok(Ok(Json(value))) => Some(value),
        _ => None,
    };
    let sonarr = match sonarr {
        Ok(Ok(Json(value))) => Some(value),
        _ => None,
    };
    let mut result = project(&args, radarr.as_ref(), sonarr.as_ref());
    result["plex"] = plex.unwrap_or_else(|_| json!({"availability":"unavailable","matches":[]}));
    result["quven"] = quven.unwrap_or_else(|_| json!({"availability":"unavailable","matches":[]}));
    result["jellyfin"] =
        jellyfin.unwrap_or_else(|_| json!({"availability":"unavailable","matches":[]}));
    result["caveat"] = json!("Radarr and Sonarr catalogues plus bounded media server samples were checked. No global absence is established. Caller-supplied IDs are not independently validated.");
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_is_bounded_and_defaults_to_first_page() {
        let items = json!([{"mediaType":"movie","title":"Example","externalId":12}]);
        let args = parse(json!({"items":items})).unwrap();
        assert_eq!(args.page, 0);
        assert_eq!(args.library_offset, 0);
        assert!(parse(json!({"items":items,"page":499,"library_offset":8})).is_some());
        assert!(parse(json!({"items":items,"page":500})).is_none());
        assert!(parse(json!({"items":items,"library_offset":10001})).is_none());
    }

    #[test]
    fn exact_external_ids_only_and_no_hidden_fields() {
        let args = parse(json!({"items":[
            {"mediaType":"movie","title":"Disney A","externalId":12},
            {"mediaType":"movie","title":"Disney B","externalId":13},
            {"mediaType":"series","title":"Crime","externalId":25}
        ]}))
        .unwrap();
        let radarr = json!({"movies":[
            {"title":"Movie A","tmdbId":12,"hasFile":true,"path":"/secret"},
            {"title":"Movie B","tmdbId":99,"hasFile":false}
        ]});
        let sonarr = json!({"series":[{"title":"Crime","tvdbId":25,"path":"/private"}]});
        let response = project(&args, Some(&radarr), Some(&sonarr));
        assert_eq!(response["results"][0]["status"], "filePresentInRadarr");
        assert_eq!(response["results"][1]["status"], "notTrackedInRadarr");
        assert_eq!(response["results"][2]["status"], "trackedInSonarr");
        assert!(!response.to_string().contains("/secret"));
        assert!(!response.to_string().contains("/private"));
        assert_eq!(response["globalLibraryCompleteness"], false);
    }

    #[test]
    fn missing_file_flag_is_not_evidence_of_missing_file() {
        let args = parse(json!({"items":[
            {"mediaType":"movie","title":"Example","externalId":12}
        ]}))
        .unwrap();
        let radarr = json!({"movies":[{"tmdbId":12,"title":"Example"}]});
        let response = project(&args, Some(&radarr), None);
        assert_eq!(
            response["results"][0]["status"],
            "fileStatusUnknownInRadarr"
        );
        assert_eq!(response["availability"], "partial");
    }

    #[test]
    fn unknown_catalog_does_not_mean_missing_and_duplicates_rejected() {
        let args = parse(json!({"items":[
            {"mediaType":"movie","title":"Unknown","externalId":33}
        ]}))
        .unwrap();
        let response = project(&args, None, None);
        assert_eq!(response["results"][0]["status"], "sourceUnavailable");
        assert!(parse(json!({"items":[
            {"mediaType":"movie","title":"A","externalId":33},
            {"mediaType":"movie","title":"B","externalId":33}
        ]}))
        .is_none());
        assert!(parse(json!({"items":[
            {"mediaType":"series","title":"A","externalId":0}
        ]}))
        .is_none());
    }
}
