//! Bounded, read-only inspection of each installation's ARR policies.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

#[path = "mcp_arr_add_options.rs"]
mod add_options;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Radarr,
    Sonarr,
    Lidarr,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    #[default]
    Both,
    CustomFormats,
    QualityProfiles,
    AddOptions,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    source: Source,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    offset: usize,
}

pub(super) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["source"],
        "properties":{"source":{"type":"string","enum":["sonarr","radarr","lidarr"]},
            "kind":{"type":"string","enum":["both","customFormats","qualityProfiles","addOptions"]},
            "offset":{"type":"integer","minimum":0,"maximum":10000}}})
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    (args.offset <= 10_000
        && (!matches!(args.source, Source::Lidarr) || matches!(args.kind, Kind::AddOptions))
        && (!matches!(args.kind, Kind::AddOptions) || args.offset == 0))
        .then_some(args)
}

fn short_text(value: &Value, max: usize) -> Option<String> {
    let value = value.as_str()?.trim();
    (!value.is_empty() && value.chars().count() <= max).then(|| value.to_owned())
}

fn custom_format(row: &Value) -> Value {
    let specifications: Vec<Value> = row["specifications"]
        .as_array()
        .into_iter()
        .flatten()
        .take(20)
        .map(|spec| {
            let fields: Vec<Value> = spec["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .take(20)
                .filter_map(|field| {
                    let name = short_text(&field["name"], 80)?;
                    let value = &field["value"];
                    let safe_value = match value {
                        Value::Bool(_) | Value::Number(_) => Some(value.clone()),
                        Value::String(_) => short_text(value, 180).map(Value::String),
                        _ => None,
                    };
                    Some(json!({"name":name,"value":safe_value}))
                })
                .collect();
            json!({"name":short_text(&spec["name"], 180),
                "implementation":short_text(&spec["implementation"], 100),
                "negate":spec["negate"].as_bool(),
                "required":spec["required"].as_bool(),
                "fields":fields,
                "fieldsTruncated":spec["fields"].as_array().is_some_and(|a| a.len() > 20)})
        })
        .collect();
    json!({"id":row["id"].as_u64(),"name":short_text(&row["name"], 180),
        "specifications":specifications,
        "specificationsTruncated":row["specifications"].as_array().is_some_and(|a| a.len() > 20)})
}

fn quality_profile(row: &Value) -> Value {
    let format_scores: Vec<Value> = row["formatItems"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .map(|item| {
            json!({"format":item["format"].as_u64(),
            "name":short_text(&item["name"], 180),"score":item["score"].as_i64()})
        })
        .collect();
    let qualities: Vec<Value> = row["items"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .map(|item| {
            let children = item["items"].as_array();
            let members: Vec<Value> = children
                .into_iter()
                .flatten()
                .take(25)
                .map(|member| {
                    json!({"allowed":member["allowed"].as_bool(),
                        "qualityId":member["quality"]["id"].as_u64(),
                        "qualityName":short_text(&member["quality"]["name"], 180)})
                })
                .collect();
            json!({"allowed":item["allowed"].as_bool(),
                "qualityId":item["quality"]["id"].as_u64(),
                "qualityName":short_text(&item["quality"]["name"], 180),
                "groupName":short_text(&item["name"], 180),
                "grouped":children.is_some(),
                "groupMembers":members,
                "groupMembersTruncated":children.is_some_and(|rows| rows.len() > 25)})
        })
        .collect();
    json!({"id":row["id"].as_u64(),"name":short_text(&row["name"], 180),
        "upgradeAllowed":row["upgradeAllowed"].as_bool(),
        "cutoff":row["cutoff"].as_u64(),
        "cutoffFormatScore":row["cutoffFormatScore"].as_i64(),
        "minFormatScore":row["minFormatScore"].as_i64(),
        "minUpgradeFormatScore":row["minUpgradeFormatScore"].as_i64(),
        "formatItems":format_scores,
        "formatItemsTruncated":row["formatItems"].as_array().is_some_and(|a| a.len() > 100),
        "qualityItems":qualities,
        "qualityItemsTruncated":row["items"].as_array().is_some_and(|a| a.len() > 100)})
}

fn project(response: Option<Value>, offset: usize, mapper: fn(&Value) -> Value) -> Value {
    let Some(rows) = response.and_then(|v| v.as_array().cloned()) else {
        return json!({"availability":"unavailable","items":[],"nextOffset":null});
    };
    let items: Vec<Value> = rows.iter().skip(offset).take(50).map(mapper).collect();
    let next = offset.saturating_add(items.len());
    json!({"availability":"confirmed","items":items,"total":rows.len(),
        "offset":offset,"nextOffset":(next < rows.len()).then_some(next),
        "readOnly":true,"configurationIsNotReleaseVerification":true})
}

async fn fetch_config(client: &ArrClient<'_>, endpoint: &str) -> Option<Value> {
    let errors = ReadErrors {
        transport: "ARR configuration unavailable",
        status: "ARR configuration rejected",
        json: "ARR configuration is invalid",
    };
    client.get_json(endpoint, errors).await.ok()
}

pub(super) async fn read_profiles(c: Shared, args: Args) -> Value {
    let (source, settings) = match args.source {
        Source::Radarr => ("radarr", c.settings.read().await.clone()),
        Source::Sonarr => ("sonarr", c.sonarr.read().await.clone()),
        Source::Lidarr => ("lidarr", c.lidarr.read().await.clone()),
    };
    let Some(settings) = settings else {
        return json!({"source":source,"availability":"unavailable","configured":false,
            "readOnly":true});
    };
    if matches!(args.kind, Kind::AddOptions) {
        return add_options::read(&c, args.source, source, settings).await;
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(25), async {
        let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
        let custom = async {
            if matches!(args.kind, Kind::Both | Kind::CustomFormats) {
                fetch_config(&client, "/api/v3/customformat").await
            } else {
                None
            }
        };
        let quality = async {
            if matches!(args.kind, Kind::Both | Kind::QualityProfiles) {
                fetch_config(&client, "/api/v3/qualityprofile").await
            } else {
                None
            }
        };
        let (custom, quality) = tokio::join!(custom, quality);
        let include_custom = matches!(args.kind, Kind::Both | Kind::CustomFormats);
        let include_quality = matches!(args.kind, Kind::Both | Kind::QualityProfiles);
        let custom_ok = custom.as_ref().is_some_and(Value::is_array);
        let quality_ok = quality.as_ref().is_some_and(Value::is_array);
        let success = (!include_custom || custom_ok) && (!include_quality || quality_ok);
        let any = (include_custom && custom_ok) || (include_quality && quality_ok);
        Some(json!({"source":source,"configured":true,"readOnly":true,
            "availability":if success {"confirmed"} else if any {"partial"} else {"unavailable"},
            "customFormats":include_custom.then(|| project(custom, args.offset, custom_format)),
            "qualityProfiles":include_quality.then(|| project(quality, args.offset, quality_profile)),
            "policySource":"configuredARR","preferencesAssumed":false}))
    })
    .await
    .ok()
    .flatten();
    result.unwrap_or_else(
        || json!({"source":source,"availability":"unavailable","configured":true,"readOnly":true}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_source_and_excessive_offsets() {
        assert!(parse(json!({"source":"radarr","offset":0})).is_some());
        assert!(parse(json!({"source":"sonarr","kind":"customFormats"})).is_some());
        assert!(parse(json!({"source":"other"})).is_none());
        assert!(parse(json!({"source":"radarr","offset":10001})).is_none());
        assert!(parse(json!({"source":"radarr","key":"secret"})).is_none());
        assert!(parse(json!({"source":"lidarr","kind":"addOptions"})).is_some());
        assert!(parse(json!({"source":"lidarr"})).is_none());
        assert!(parse(json!({"source":"radarr","kind":"addOptions","offset":1})).is_none());
    }

    #[test]
    fn arbitrary_custom_names_are_preserved_without_french_defaults() {
        let result = project(
            Some(json!([{"id":7,"name":"My personal audio rule",
                "specifications":[{"name":"Audio","implementation":"LanguageSpecification",
                    "negate":false,"required":true,"fields":[{"name":"value","value":42}]}],
                "apiKey":"private"}])),
            0,
            custom_format,
        );
        assert_eq!(result["items"][0]["name"], "My personal audio rule");
        assert_eq!(
            result["items"][0]["specifications"][0]["fields"][0]["value"],
            42
        );
        assert!(!result.to_string().contains("private"));
        assert_eq!(result["configurationIsNotReleaseVerification"], true);
    }

    #[test]
    fn quality_scores_are_per_profile_and_missing_fields_remain_unknown() {
        let result = quality_profile(&json!({"id":3,"name":"4K",
            "formatItems":[{"format":7,"name":"My format","score":125}],
            "items":[{"quality":{"id":4,"name":"Bluray"},"allowed":true}]}));
        assert_eq!(result["formatItems"][0]["score"], 125);
        assert_eq!(result["qualityItems"][0]["allowed"], true);
        assert!(result["minFormatScore"].is_null());
    }
    #[test]
    fn grouped_qualities_preserve_user_defined_members_and_allowed_flags() {
        let projected = quality_profile(&json!({"id":4,"name":"Custom",
            "items":[{"name":"User group","allowed":true,"items":[
                {"quality":{"id":3,"name":"WEB-DL"},"allowed":true},
                {"quality":{"id":4,"name":"HDTV"},"allowed":false}]}]}));
        let group = &projected["qualityItems"][0];
        assert_eq!(group["grouped"], true);
        assert_eq!(group["groupName"], "User group");
        assert_eq!(group["groupMembers"][0]["qualityId"], 3);
        assert_eq!(group["groupMembers"][1]["qualityName"], "HDTV");
        assert_eq!(group["groupMembers"][1]["allowed"], false);
        assert_eq!(group["groupMembersTruncated"], false);
    }
}
