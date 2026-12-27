//! Read-only release discovery; filename language markers are not audio verification.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    query: String,
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let mut args: Args = serde_json::from_value(value).ok()?;
    args.query = args.query.trim().to_owned();
    (!args.query.is_empty()
        && args.query.chars().count() <= 180
        && !args.query.chars().any(char::is_control))
    .then_some(args)
}

fn language_hints(title: &str) -> Vec<&'static str> {
    let upper = title.to_uppercase();
    let tokens: Vec<&str> = upper
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    [
        "VFF",
        "VFQ",
        "VF",
        "FRENCH",
        "TRUEFRENCH",
        "MULTI",
        "VOSTFR",
    ]
    .into_iter()
    .filter(|marker| tokens.contains(marker))
    .collect()
}

fn quality_hints(title: &str) -> Vec<&'static str> {
    let upper = title.to_uppercase();
    let tokens: Vec<_> = upper.split(|c: char| !c.is_alphanumeric()).collect();
    ["480P", "720P", "1080P", "2160P", "AV1", "HEVC", "HDR", "DV"]
        .into_iter()
        .filter(|marker| tokens.contains(marker))
        .collect()
}

fn project(value: &Value) -> Value {
    let Some(rows) = value.as_array() else {
        return json!({"availability":"unavailable","releases":[],"readOnly":true});
    };
    let releases: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            let title = row["title"].as_str()?;
            if title.is_empty() || title.chars().count() > 500 {
                return None;
            }
            Some(json!({"title":title,"languageHints":language_hints(title),
                "languageVerified":false,"identityVerified":false,
                "qualityHints":quality_hints(title),"qualityVerified":false,
                "size":row["size"].as_u64(),"seeders":row["seeders"].as_u64(),
                "grabAvailable":false}))
        })
        .take(50)
        .collect();
    json!({"availability":"partial","source":"prowlarr","releases":releases,
        "totalSourceResults":rows.len(),"truncated":rows.len()>50,
        "readOnly":true,"grabAvailable":false,"absenceEstablished":false})
}

pub(super) async fn search(c: Shared, args: Args) -> Value {
    let response = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let settings = c.prowlarr.read().await.clone()?;
        let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
        let response = client
            .get("/api/v1/search")
            .query(&[("query", args.query.as_str()), ("type", "search")])
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let value: Value = ArrClient::parse_json_response(
            response,
            ReadErrors {
                transport: "Release search interrupted",
                status: "Release search rejected",
                json: "Invalid release search response",
            },
        )
        .await
        .ok()?;
        Some(project(&value))
    })
    .await
    .ok()
    .flatten();
    response.unwrap_or_else(|| json!({"availability":"unavailable","releases":[],"readOnly":true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_markers_are_exact_tokens_not_audio_claims() {
        assert_eq!(language_hints("Crime.S01.MULTi.VFF"), vec!["VFF", "MULTI"]);
        assert_eq!(language_hints("Crime.VOSTFR"), vec!["VOSTFR"]);
        assert!(language_hints("Crime.VFX").is_empty());
    }

    #[test]
    fn quality_markers_are_hints_only() {
        assert_eq!(
            quality_hints("Example.1080p.AV1.HDR"),
            vec!["1080P", "AV1", "HDR"]
        );
        assert!(quality_hints("Example.1080px").is_empty());
        let result = project(&json!([{"title":"Example.1080p"}]));
        assert_eq!(result["releases"][0]["qualityVerified"], false);
    }

    #[test]
    fn projection_never_exposes_grab_urls_or_claims_identity() {
        let result = project(&json!([{"title":"Crime.VFF","downloadUrl":"secret"}]));
        assert_eq!(result["releases"][0]["languageVerified"], false);
        assert_eq!(result["releases"][0]["identityVerified"], false);
        assert!(!result.to_string().contains("secret"));
    }
}
