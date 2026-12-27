//! Reuse existing ARR interactive *read* endpoints without exposing grab identities.
//! ARR's language metadata is an upstream classification, not a decoded audio track.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Radarr,
    Sonarr,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Args {
    source: Source,
    movie_id: Option<u64>,
    series_id: Option<u64>,
    episode_id: Option<u64>,
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    match args.source {
        Source::Radarr if args.movie_id.is_some_and(|id| id > 0) => {
            (args.series_id.is_none() && args.episode_id.is_none()).then_some(args)
        }
        Source::Sonarr
            if args.series_id.is_some_and(|id| id > 0)
                && args.episode_id.is_some_and(|id| id > 0) =>
        {
            args.movie_id.is_none().then_some(args)
        }
        _ => None,
    }
}

#[path = "arr_queue.rs"]
mod queue;
#[path = "arr_selection.rs"]
mod selection;
use selection::{advertised_codecs, rejection_categories};
pub(in crate::gateway) use selection::{
    fingerprint, override_reasons, reference as candidate_reference,
};
pub(super) use selection::{parse_selection, target_schema};

pub(super) async fn read_queue(c: Shared, args: Args) -> Value {
    queue::read(c, args).await
}

fn language_projection(value: &Value) -> Vec<Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .take(12)
        .filter_map(|language| {
            let id = language["id"].as_u64();
            let name = language["name"]
                .as_str()
                .filter(|name| !name.is_empty() && name.chars().count() <= 80);
            (id.is_some() || name.is_some()).then(|| json!({"id":id,"name":name}))
        })
        .collect()
}

fn release_projection(release: &Value) -> Option<Value> {
    let title = release["title"].as_str()?.trim();
    if title.is_empty() || title.chars().count() > 500 {
        return None;
    }
    let rejected = release["rejected"].as_bool();
    let rejection_count = release["rejections"].as_array().map(Vec::len);
    let conflicting = rejected == Some(false) && rejection_count.is_some_and(|count| count > 0);
    let evaluation = if conflicting {
        "conflictingMetadata"
    } else {
        match rejected {
            Some(true) => "rejected",
            Some(false) => "notRejected",
            None => "unknown",
        }
    };
    let quality = release["quality"]
        .as_str()
        .filter(|value| !value.is_empty() && value.chars().count() <= 100);
    let languages = language_projection(&release["languages"]);
    let languages_available = !languages.is_empty();
    Some(json!({
        "title":title,
        "qualityName":quality,
        "advertisedVideoCodecs":advertised_codecs(title),
        "videoCodecVerified":false,
        "indexerName":release["indexer"].as_str().filter(|s| !s.is_empty() && s.len() <= 100
            && s.chars().all(|c| c.is_alphanumeric() || " ._-()".contains(c))),
        "sizeBytes":release["size"].as_u64(),
        "seeders":release["seeders"].as_u64(),
        "arrRejected":rejected,
        "rejectionClass":selection::rejection_class(release),
        "minimumScore":selection::minimum_score(release),
        "arrEvaluation":evaluation,
        "arrRejectionCount":rejection_count,
        "arrRejectionHints":rejection_categories(release),
        "arrRejectionMetadataConflict":conflicting,
        "arrCustomFormatScore":release["customFormatScore"].as_i64(),
        "arrReportedLanguages":languages,
        "arrLanguageClassificationAvailable":languages_available,
        "audioTrackVerified":false,
        "subtitleTrackVerified":false,
        "candidateIdentityVerified":false,
        "grabAvailable":false
    }))
}

fn project(source: &str, value: &Value) -> Value {
    scoped_project(source, value, "", None)
}

fn scoped_project(source: &str, value: &Value, scope: &str, choice: Option<&str>) -> Value {
    let Some(rows) = value["releases"].as_array() else {
        return json!({"source":source,"availability":"unavailable","releases":[],
            "readOnly":true,"grabAvailable":false});
    };
    const LIMIT: usize = 50;
    let mut releases = Vec::new();
    let mut eligible = 0;
    for row in rows {
        let Some(mut release) = release_projection(row) else {
            continue;
        };
        let reference = selection::reference(scope, row);
        if choice.is_some() && reference.as_deref() != choice {
            continue;
        }
        let selectable = reference.is_some();
        let profile = release["rejectionClass"] == "profileScore";
        release["comparisonEligible"] = json!(selectable);
        release["grabAvailable"] = json!(selectable && release["arrRejected"] == false);
        release["overrideEligible"] = json!(selectable && profile);
        if selectable && profile {
            release["overrideReasons"] = selection::override_reasons(row);
        }
        release["selectionRef"] = json!(reference);
        eligible += 1;
        if releases.len() < LIMIT {
            releases.push(release);
        }
    }
    if choice.is_some() && eligible != 1 {
        releases.clear();
    }
    let shown = releases.len();
    let truncated = eligible > LIMIT || value["truncated"].as_bool() == Some(true);
    let coverage = value
        .get("movieIdCoverage")
        .and_then(Value::as_object)
        .map(|row| {
            json!({"matching":row["matching"].as_u64(),
            "missing":row["missing"].as_u64(),
            "mismatched":row["mismatched"].as_u64(),
            "invalid":row["invalid"].as_u64()})
        });
    json!({"source":source,"availability":"partial","releases":releases,
        "totalSourceResults":value["total"].as_u64(),
        "sourceTruncated":value["truncated"].as_bool(),
        "shown":shown,"excludedFromProjection":rows.len()-eligible,
        "selectionRequested":choice.is_some(),"selectionMatched":choice.map(|_| eligible == 1),
        "truncated":truncated,"movieIdCoverage":coverage,
        "readOnly":true,"grabAvailable":false,
        "languageEvidence":"ARR classification only; inspect the downloaded file to verify audio",
        "identityEvidence":"ARR scoped interactive search; candidate association not independently revalidated"})
}

const GATEWAY_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

async fn identity(c: &Shared, args: &Args, origin: &str) -> Option<String> {
    let (source, parent, item, settings) = match args.source {
        Source::Radarr => ("radarr", args.movie_id?, 0, c.settings.read().await.clone()),
        Source::Sonarr => (
            "sonarr",
            args.series_id?,
            args.episode_id?,
            c.sonarr.read().await.clone(),
        ),
    };
    let settings = settings?;
    Some(release_review::scope(
        origin, source, parent, item, &settings,
    ))
}

/// Rechecks the exact selection before recording a human review.
pub(in crate::gateway) async fn review(
    c: Shared,
    origin: GrantedOrigin,
    input: Value,
) -> Option<Value> {
    review_checked(c, origin, input).await.ok()
}

/// Preserves provider availability separately from a missing exact reference.
pub(in crate::gateway) async fn review_checked(
    c: Shared,
    origin: GrantedOrigin,
    input: Value,
) -> Result<Value, ApiError> {
    use crate::gateway::arr_failure::ArrFailure;
    let changed = || ArrFailure::SelectionChanged.response();
    let (args, choice) = parse_selection(input).ok_or_else(changed)?;
    let choice = choice.ok_or_else(changed)?;
    let result = read_candidates(c, args, origin, Some(choice)).await;
    crate::gateway::arr_failure::selected(result)
}

pub(super) async fn read_candidates(
    c: Shared,
    args: Args,
    origin: GrantedOrigin,
    choice: Option<String>,
) -> Value {
    let source = match args.source {
        Source::Radarr => "radarr",
        Source::Sonarr => "sonarr",
    };
    let Some(key) = identity(&c, &args, &origin.0).await else {
        return project(source, &Value::Null);
    };
    let state = c.clone();
    let expected = key.clone();
    let key = selection::cache_key(key, choice.as_deref());
    let read = async move {
        let response = match args.source {
            Source::Radarr => {
                let id = args.movie_id.unwrap_or_default();
                crate::radarr_search::radarr_releases(Path(id), State(state.clone())).await
            }
            Source::Sonarr => {
                let series = args.series_id.unwrap_or_default();
                let episode = args.episode_id.unwrap_or_default();
                let path = Path((series, episode));
                crate::search::sonarr_episode_releases(path, State(state.clone())).await
            }
        };
        let current = identity(&state, &args, &origin.0).await;
        match response {
            Ok(Json(value)) if current.as_ref() == Some(&expected) => {
                scoped_project(source, &value, &expected, choice.as_deref())
            }
            _ => project(source, &Value::Null),
        }
    };
    c.gateway
        .candidates
        .run(key, source, GATEWAY_WAIT, read)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_source_specific_ids_and_unknown_fields() {
        assert!(parse(json!({"source":"radarr","movieId":42})).is_some());
        assert!(parse(json!({"source":"sonarr","seriesId":7,"episodeId":8})).is_some());
        assert!(parse(json!({"source":"sonarr","movieId":42})).is_none());
        assert!(parse(json!({"source":"radarr","movieId":42,"episodeId":8})).is_none());
        assert!(parse(json!({"source":"radarr","movieId":0})).is_none());
        assert!(parse(json!({"source":"radarr","movieId":42,"apiKey":"private"})).is_none());
    }

    #[test]
    fn structured_language_and_arr_evaluation_without_grab_identity() {
        let data = json!({"releases":[{"title":"Documentary MULTi",
            "languages":[{"id":2,"name":"English"},{"id":1,"name":"French"}],
            "rejected":false,"customFormatScore":125,"quality":"Bluray",
            "guid":"private-guid","downloadUrl":"private-url","indexerId":8}],
            "total":1,"truncated":false});
        let result = project("sonarr", &data);
        assert_eq!(result["releases"][0]["arrCustomFormatScore"], 125);
        assert_eq!(
            result["releases"][0]["arrReportedLanguages"][1]["name"],
            "French"
        );
        assert_eq!(result["releases"][0]["audioTrackVerified"], false);
        assert_eq!(result["releases"][0]["grabAvailable"], false);
        assert!(!result.to_string().contains("private-guid"));
        assert!(!result.to_string().contains("private-url"));
    }

    #[test]
    fn codec_hints_are_bounded_and_distinct() {
        assert_eq!(advertised_codecs("Demo.x265.HEVC-AV1"), ["HEVC", "AV1"]);
        assert!(advertised_codecs("AV123").is_empty());
    }

    #[test]
    fn unclassified_language_does_not_infer_french_from_multi() {
        let result = project(
            "radarr",
            &json!({"releases":[{"title":"Movie MULTi","rejected":null}],"total":1}),
        );
        assert_eq!(
            result["releases"][0]["arrLanguageClassificationAvailable"],
            false
        );
        assert_eq!(result["releases"][0]["arrEvaluation"], "unknown");
    }
    #[test]
    fn contradictory_rejections_are_never_treated_as_accepted() {
        let data = json!({"releases":[
            {"title":"Conflicting","rejected":false,"rejections":["Rejected by profile"]},
            {"title":"Rejected","rejected":true,"rejections":[]},
            {"title":"Unknown","rejections":[]}
        ],"total":3});
        let result = project("radarr", &data);
        assert_eq!(
            result["releases"][0]["arrEvaluation"],
            "conflictingMetadata"
        );
        assert_eq!(result["releases"][0]["arrRejectionMetadataConflict"], true);
        assert_eq!(result["releases"][0]["arrRejectionCount"], 1);
        assert_eq!(result["releases"][1]["arrEvaluation"], "rejected");
        assert_eq!(result["releases"][2]["arrEvaluation"], "unknown");
    }

    #[test]
    fn empty_language_metadata_and_skipped_titles_remain_explicit() {
        let data = json!({"releases":[
            {"title":"","languages":[]},
            {"title":"Movie MULTi","languages":[]},
            {"title":"Movie VOSTFR","languages":[{"id":null,"name":null}]}
        ],"total":3,"truncated":false});
        let result = project("sonarr", &data);
        assert_eq!(result["shown"], 2);
        assert_eq!(result["excludedFromProjection"], 1);
        assert_eq!(result["truncated"], false);
        assert_eq!(
            result["releases"][0]["arrLanguageClassificationAvailable"],
            false
        );
        assert_eq!(
            result["releases"][1]["arrLanguageClassificationAvailable"],
            false
        );
    }
}

#[cfg(test)]
#[tokio::test]
async fn repeated_episode_reads_share_one_verified_search_per_assistant() {
    use axum::{routing::get, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let app = Router::new()
        .route(
            "/api/v3/episode/8",
            get(|| async { Json(json!({"id":8,"seriesId":7})) }),
        )
        .route(
            "/api/v3/release",
            get(move || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Json(json!([{"title":"Example","guid":"private"}])) }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    *c.sonarr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    });
    let args = || parse(json!({"source":"sonarr","seriesId":7,"episodeId":8})).unwrap();
    let read = |key: &str| read_candidates(c.clone(), args(), GrantedOrigin(key.into()), None);
    let (first, second) = tokio::join!(read("one"), read("one"));
    assert_eq!(observed.load(Ordering::SeqCst), 1);
    assert_eq!(first["shown"], 1);
    assert_eq!(second["shown"], 1);
    assert_eq!(first["grabAvailable"], false);
    assert!(!first.to_string().contains("private"));
    assert_eq!(read("two").await["sharedRead"], false);
    assert_eq!(observed.load(Ordering::SeqCst), 2);
    *c.sonarr.write().await = None;
    assert_eq!(read("one").await["availability"], "unavailable");
    task.abort();
}
