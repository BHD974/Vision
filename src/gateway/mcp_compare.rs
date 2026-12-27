//! Read-only canonical ID comparison, without extrapolating global collection completeness.
use super::catalog_index::{Evidence, Index};
use super::*;
use serde::Deserialize;
use std::collections::HashSet;
use tokio::time::{timeout_at, Duration, Instant};

const BUDGET: Duration = Duration::from_secs(12);

impl CompareArgs {
    fn needs(&self, kind: &str) -> bool {
        self.items.iter().any(|entry| {
            matches!(
                (entry.media_type, kind),
                (Kind::Movie, "movie") | (Kind::Series, "show")
            )
        })
    }
}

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

pub(super) fn project(args: &CompareArgs, radarr: Option<&Value>, sonarr: Option<&Value>) -> Value {
    let ids = args.items.iter().map(|item| item.external_id);
    let movies = Index::new(radarr, "movies", "tmdbId", ids.clone());
    let series = Index::new(sonarr, "series", "tvdbId", ids);
    let mut results = Vec::new();
    for entry in &args.items {
        let (source, index) = match entry.media_type {
            Kind::Movie => ("radarr", &movies),
            Kind::Series => ("sonarr", &series),
        };
        let (status, title) = match (index.get(entry.external_id), entry.media_type) {
            (Evidence::Unavailable, _) => ("sourceUnavailable", None),
            (Evidence::Ambiguous, _) => ("ambiguousExternalId", None),
            (Evidence::Incomplete, _) => ("identityCoverageIncomplete", None),
            (Evidence::Missing, Kind::Movie) => ("notTrackedInRadarr", None),
            (Evidence::Missing, Kind::Series) => ("notTrackedInSonarr", None),
            (Evidence::Unique(item), Kind::Movie) => (
                match item["hasFile"].as_bool() {
                    Some(true) => "filePresentInRadarr",
                    Some(false) => "trackedWithoutFileInRadarr",
                    None => "fileStatusUnknownInRadarr",
                },
                item["title"].as_str(),
            ),
            (Evidence::Unique(item), Kind::Series) => ("trackedInSonarr", item["title"].as_str()),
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
    let availability = match (movies.coverage(), series.coverage()) {
        ("confirmed", "confirmed") => "confirmed",
        ("unavailable", "unavailable") => "unavailable",
        _ => "partial",
    };
    json!({
        "readOnly":true,"availability":availability,"results":results,
        "catalogCoverage":{"radarr":movies.coverage(),"sonarr":series.coverage()},
        "caveat":"Only Radarr and Sonarr catalogues were checked; results do not prove absence from Plex, Jellyfin or Quven. Caller-supplied external IDs are not independently validated.",
        "globalLibraryCompleteness":false
    })
}

// Positive matches only: a bounded inventory sample cannot establish absence.
async fn plex_matches(c: Shared, args: &CompareArgs, deadline: Instant) -> Value {
    let read = crate::plex::overview(State(c.clone()));
    let Ok(Ok(Json(overview))) = timeout_at(deadline, read).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let Some(libraries) = overview["libraries"].as_array() else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let mut matches = Vec::new();
    let mut pages = 0;
    let mut completed = 0;
    for library in libraries.iter().skip(args.library_offset).take(8) {
        if Instant::now() >= deadline {
            break;
        }
        let Some(kind) = library["type"].as_str() else {
            continue;
        };
        if !args.needs(kind) {
            continue;
        }
        let Some(id) = library["id"].as_str().and_then(|id| id.parse::<u64>().ok()) else {
            continue;
        };
        pages += 1;
        let read = crate::plex::library_inventory(State(c.clone()), Path((id, args.page * 50)));
        let Ok(Ok(Json(page))) = timeout_at(deadline, read).await else {
            continue;
        };
        if let Some(items) = page["items"].as_array() {
            completed += 1;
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
        "pagesCompleted":completed,"deadlineReached":Instant::now() >= deadline,
        "coverage":"selectedPageOfUpToEightLibraries","page":args.page,"libraryOffset":args.library_offset,"absenceEstablished":false})
}

async fn quven_matches(c: Shared, args: &CompareArgs, deadline: Instant) -> Value {
    let read = crate::quven::libraries(State(c.clone()));
    let Ok(Ok(Json(libraries))) = timeout_at(deadline, read).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let Ok(libraries) = serde_json::to_value(libraries) else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let mut matches = Vec::new();
    let mut pages = 0;
    let mut completed = 0;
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
            if !args.needs(kind) || Instant::now() >= deadline {
                continue;
            }
            pages += 1;
            let read = crate::quven::inventory::list(
                State(c.clone()),
                Path((id.to_owned(), kind.to_owned(), args.page + 1)),
            );
            let Ok(Ok(Json(page))) = timeout_at(deadline, read).await else {
                continue;
            };
            let Ok(page) = serde_json::to_value(page) else {
                continue;
            };
            let Some(items) = page["items"].as_array() else {
                continue;
            };
            completed += 1;
            for entry in &args.items {
                if !matches!(
                    (entry.media_type, kind),
                    (Kind::Movie, "movie") | (Kind::Series, "show")
                ) {
                    continue;
                }
                if items
                    .iter()
                    .any(|item| item[field].as_u64() == Some(entry.external_id))
                {
                    matches.push(json!({"externalId":entry.external_id,"idSystem":prefix,
                        "libraryId":id,"status":"listedInQuven"}));
                }
            }
        }
    }
    json!({"availability":"partial","matches":matches,"pagesAttempted":pages,
        "pagesCompleted":completed,"deadlineReached":Instant::now() >= deadline,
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
    let deadline = Instant::now() + BUDGET;
    let radarr = crate::radarr_catalog::search_catalog(c.clone(), false);
    let sonarr = crate::sonarr_catalog::search_catalog(c.clone());
    let (radarr, sonarr, plex, quven, jellyfin) = tokio::join!(
        timeout_at(deadline, radarr),
        timeout_at(deadline, sonarr),
        plex_matches(c.clone(), &args, deadline),
        quven_matches(c.clone(), &args, deadline),
        timeout_at(deadline, jellyfin_matches(c, &args))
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
    result["plex"] = plex;
    result["quven"] = quven;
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
        assert!(args.needs("movie"));
        assert!(!args.needs("show"));
        assert!(!args.needs("episode"));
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
