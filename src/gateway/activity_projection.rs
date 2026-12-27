//! Closed assistant projection. ARR source titles can contain absolute file paths.
use super::*;

fn title(value: &Value) -> Option<&str> {
    let text = value.as_str()?.trim();
    if text.is_empty()
        || text.len() > 256
        || text.chars().any(char::is_control)
        || text.contains(['/', '\\', '=', '?', '@', '%'])
    {
        return None;
    }
    Some(text)
}

fn event(row: &Value) -> Value {
    let label = title(&row["mediaTitle"]);
    let date = row["date"].as_str().filter(|v| {
        v.len() <= 40
            && v.bytes()
                .all(|b| b.is_ascii_digit() || b"-:TZ.+".contains(&b))
    });
    let kind = row["eventType"]
        .as_str()
        .filter(|v| v.len() <= 64 && v.bytes().all(|b| b.is_ascii_alphanumeric()));
    json!({
        "mediaTitle":label,"title":null,"date":date,"eventType":kind,
        "movieId":row["movieId"].as_u64(),"seriesId":row["seriesId"].as_u64()
    })
}

/// Excludes release strings, artwork paths and unrecognized provider fields.
pub(super) fn sources(report: &Value) -> Vec<Value> {
    let Some(rows) = report["sources"].as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|source| {
            let name = source["source"].as_str()?;
            if !matches!(name, "Radarr" | "Sonarr") {
                return None;
            }
            let items = source["items"].as_array();
            let status = match (source["status"].as_str(), items) {
                (Some("ok"), Some(_)) => "ok",
                (Some("unconfigured"), _) => "unconfigured",
                _ => "unavailable",
            };
            let projected: Vec<_> = items
                .filter(|_| status == "ok")
                .into_iter()
                .flatten()
                .map(event)
                .collect();
            Some(json!({"source":name,"status":status,"items":projected}))
        })
        .collect()
}

/// Reports availability from the two independent ARR observations.
pub(super) fn availability(sources: &[Value]) -> &'static str {
    let readable = sources.iter().any(|source| source["status"] == "ok");
    let complete = sources.len() == 2
        && sources[0]["source"] != sources[1]["source"]
        && sources
            .iter()
            .all(|source| matches!(source["status"].as_str(), Some("ok" | "unconfigured")));
    match (readable, complete) {
        (true, true) => "confirmed",
        (true, false) => "partial",
        (false, _) => "unavailable",
    }
}

#[test]
fn activity_keeps_catalogue_identity_without_paths_or_release_text() {
    let report = json!({"sources":[{"source":"Sonarr","status":"ok","items":[
        {"title":"/private/path","mediaTitle":"Example","seriesId":12,
         "poster":"https://private/art","date":"2026-01-01T10:00:00Z","eventType":"grabbed"},
        {"mediaTitle":"C:\\private\\path","eventType":"https://private","date":"private"},
        {"mediaTitle":"https%3A%2F%2Fprivate","title":"private","apiKey":"private"}
    ]}]});
    let result = sources(&report);
    let first = &result[0]["items"][0];
    assert_eq!(first["seriesId"], 12);
    assert_eq!(first["mediaTitle"], "Example");
    assert_eq!(first["eventType"], "grabbed");
    assert!(first["title"].is_null());
    assert!(!json!(result).to_string().contains("private"));
}

#[test]
fn source_projection_drops_unexpected_labels_and_preserves_partial_coverage() {
    let report = json!({"sources":[
        {"source":"Radarr","status":"ok","items":[]},
        {"source":"Sonarr","status":"/private/path","items":[{"mediaTitle":"Example"}]},
        {"source":"https://private","status":"ok","items":[]}
    ]});
    let projected = sources(&report);
    assert_eq!(projected.len(), 2);
    assert_eq!(projected[1]["status"], "unavailable");
    assert_eq!(projected[1]["items"], json!([]));
    assert_eq!(availability(&projected), "partial");
    assert_eq!(availability(&projected[1..]), "unavailable");
    assert!(!json!(projected).to_string().contains("private"));
    let optional = sources(&json!({"sources":[
        {"source":"Radarr","status":"ok","items":[]},
        {"source":"Sonarr","status":"unconfigured","items":[]}
    ]}));
    assert_eq!(availability(&optional), "confirmed");
}
