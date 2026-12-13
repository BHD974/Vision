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
        "sizeBytes":release["size"].as_u64(),
        "seeders":release["seeders"].as_u64(),
        "arrRejected":rejected,
        "arrEvaluation":evaluation,
        "arrRejectionCount":rejection_count,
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
    let Some(rows) = value["releases"].as_array() else {
        return json!({"source":source,"availability":"unavailable","releases":[],
            "readOnly":true,"grabAvailable":false});
    };
    let releases: Vec<Value> = rows
        .iter()
        .filter_map(release_projection)
        .take(50)
        .collect();
    let shown = releases.len();
    let truncated = rows.len() > 50 || value["truncated"].as_bool() == Some(true);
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
        "shown":shown,"truncated":truncated,"movieIdCoverage":coverage,
        "readOnly":true,"grabAvailable":false,
        "languageEvidence":"ARR classification only; inspect the downloaded file to verify audio",
        "identityEvidence":"ARR scoped interactive search; candidate association not independently revalidated"})
}

pub(super) async fn read_candidates(c: Shared, args: Args) -> Value {
    let (source, response) = match args.source {
        Source::Radarr => {
            let movie_id = args.movie_id.unwrap_or_default();
            let response = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                crate::radarr_search::radarr_releases(Path(movie_id), State(c)),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|Json(value)| value);
            ("radarr", response)
        }
        Source::Sonarr => {
            let series_id = args.series_id.unwrap_or_default();
            let episode_id = args.episode_id.unwrap_or_default();
            let response = tokio::time::timeout(
                std::time::Duration::from_secs(60),
                crate::search::sonarr_episode_releases(Path((series_id, episode_id)), State(c)),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|Json(value)| value);
            ("sonarr", response)
        }
    };
    match response {
        Some(value) => project(source, &value),
        None => json!({"source":source,"availability":"unavailable","releases":[],
            "readOnly":true,"grabAvailable":false}),
    }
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
