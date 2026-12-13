//! Advisory comparison of a candidate with user-defined ARR preferences.
//! Names are labels only: custom-format matches and media languages remain unverified.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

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
    title: String,
    quality_profile_id: Option<u64>,
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let mut args: Args = serde_json::from_value(value).ok()?;
    args.title = args.title.trim().to_owned();
    (!args.title.is_empty()
        && args.title.chars().count() <= 500
        && !args.title.chars().any(char::is_control)
        && args.quality_profile_id != Some(0))
    .then_some(args)
}

fn title_tokens(title: &str) -> Vec<String> {
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .take(128)
        .map(str::to_lowercase)
        .collect()
}

fn label_tokens(value: &str) -> Vec<String> {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn safe_label(value: &Value) -> Option<&str> {
    let label = value.as_str()?.trim();
    (!label.is_empty() && label.chars().count() <= 180).then_some(label)
}

fn observed_format_ids(title: &str, formats: &[Value]) -> Vec<Value> {
    let tokens = title_tokens(title);
    formats
        .iter()
        .filter_map(|row| {
            let id = row["id"].as_u64().filter(|id| *id > 0)?;
            let name = safe_label(&row["name"])?;
            let expected = label_tokens(name);
            if expected.is_empty()
                || expected.len() > 5
                || !tokens.windows(expected.len()).any(|part| part == expected)
            {
                return None;
            }
            Some(json!({"id":id,"name":name,
                "evidence":"candidateTitleContainsCustomFormatLabel",
                "actualSpecificationMatchVerified":false}))
        })
        .take(30)
        .collect()
}

fn project(formats: Option<Value>, profiles: Option<Value>, args: &Args) -> Value {
    let custom_rows = formats.as_ref().and_then(Value::as_array);
    let profile_rows = profiles.as_ref().and_then(Value::as_array);
    let matched = custom_rows
        .map(|rows| observed_format_ids(&args.title, rows))
        .unwrap_or_default();
    let selected = args.quality_profile_id.and_then(|id| {
        profile_rows?
            .iter()
            .find(|row| row["id"].as_u64() == Some(id))
    });
    let scores: Vec<Value> = selected
        .and_then(|row| row["formatItems"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["format"].as_u64()?;
            let score = item["score"].as_i64()?;
            let label = safe_label(&item["name"]);
            Some(json!({"formatId":id,"name":label,"configuredScore":score,
                "candidateCustomFormatMatchVerified":false}))
        })
        .take(100)
        .collect();
    let name_matches: Vec<Value> = matched
        .iter()
        .filter_map(|match_item| {
            let id = match_item["id"].as_u64()?;
            let score = scores
                .iter()
                .find(|score| score["formatId"].as_u64() == Some(id))?;
            Some(
                json!({"formatId":id,"configuredScore":score["configuredScore"],
                "nameMentionOnly":true}),
            )
        })
        .collect();
    let configured = custom_rows.is_some() && profile_rows.is_some();
    let profile_known = args.quality_profile_id.is_none() || selected.is_some();
    json!({"availability":if configured {"partial"} else {"unavailable"},
        "readOnly":true,"qualityProfileId":args.quality_profile_id,
        "profileFound":selected.is_some(),
        "profileKnownOrNotRequested":profile_known,
        "policyConfigurationAvailable":configured,
        "customFormatLabelMentions":matched,
        "qualityProfileFormatScores":scores,
        "nameMentionsWithConfiguredScores":name_matches,
        "configurationMatchVerified":false,"mediaLanguagesVerified":false,
        "audioTrackVerified":false,"releaseIdentityVerified":false,
        "qualityCompatibilityVerified":false,"grabAvailable":false,
        "disclaimer":"Format names in candidate titles are untrusted hints, not ARR evaluations. Missing mentions are not negative matches; scores cannot be summed until ARR specifications are evaluated."})
}

pub(super) async fn assess(c: Shared, args: Args) -> Value {
    let (source, settings) = match args.source {
        Source::Radarr => ("radarr", c.settings.read().await.clone()),
        Source::Sonarr => ("sonarr", c.sonarr.read().await.clone()),
    };
    let Some(settings) = settings else {
        return json!({"source":source,"availability":"unavailable","configured":false,
            "readOnly":true,"grabAvailable":false});
    };
    let result = tokio::time::timeout(std::time::Duration::from_secs(25), async {
        let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
        let errors = || ReadErrors {
            transport: "ARR policy query interrupted",
            status: "ARR policy query rejected",
            json: "ARR policy JSON invalid",
        };
        let (formats, profiles) = tokio::join!(
            client.get_json::<Value>("/api/v3/customformat", errors()),
            client.get_json::<Value>("/api/v3/qualityprofile", errors()),
        );
        let mut result = project(formats.ok(), profiles.ok(), &args);
        result["source"] = json!(source);
        result["configured"] = json!(true);
        Some(result)
    })
    .await
    .ok()
    .flatten();
    result.unwrap_or_else(|| {
        json!({"source":source,"availability":"unavailable","configured":true,
            "readOnly":true,"grabAvailable":false})
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_requests_and_control_characters() {
        assert!(parse(json!({"source":"radarr","title":"Crime 2024"})).is_some());
        assert!(parse(json!({"source":"sonarr","title":"Crime","qualityProfileId":8})).is_some());
        assert!(parse(json!({"source":"other","title":"Crime"})).is_none());
        assert!(parse(json!({"source":"radarr","title":" \n "})).is_none());
        assert!(parse(json!({"source":"radarr","title":"Crime","qualityProfileId":0})).is_none());
    }

    #[test]
    fn custom_names_are_label_mentions_not_specification_proof() {
        let args = parse(json!({"source":"radarr","title":"Crime.MULTi.VFF",
            "qualityProfileId":7}))
        .unwrap();
        let data = project(
            Some(json!([{"id":11,"name":"MULTi"},{"id":12,"name":"VFF"},
                {"id":13,"name":"Another user custom"}])),
            Some(json!([{"id":7,"name":"Home profile",
                "formatItems":[{"format":11,"score":100},
                    {"format":12,"score":250}]}])),
            &args,
        );
        assert_eq!(
            data["customFormatLabelMentions"].as_array().unwrap().len(),
            2
        );
        assert_eq!(
            data["nameMentionsWithConfiguredScores"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(data["configurationMatchVerified"], false);
        assert_eq!(data["audioTrackVerified"], false);
        assert_eq!(data["grabAvailable"], false);
    }

    #[test]
    fn missing_provider_data_never_implies_acceptable_release() {
        let args = parse(json!({"source":"sonarr","title":"Crime.VOSTFR"})).unwrap();
        let data = project(None, None, &args);
        assert_eq!(data["availability"], "unavailable");
        assert_eq!(data["qualityCompatibilityVerified"], false);
    }

    #[test]
    fn name_fragment_does_not_match_arbitrary_format() {
        let matched = observed_format_ids(
            "DOC.DRAMA",
            &[json!({"id":1,"name":"RAM"}), json!({"id":2,"name":"DRAMA"})],
        );
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0]["id"], 2);
    }
}
