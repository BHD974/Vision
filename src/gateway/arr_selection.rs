//! Opaque comparison references for read-only ARR candidates.
use super::*;

pub(in crate::gateway::mcp) fn target_schema(name: &str) -> Value {
    let mut schema = json!({"type":"object","additionalProperties":false,"required":["source"],
    "properties":{"source":{"type":"string","enum":["sonarr","radarr"]},
        "movieId":{"type":"integer","minimum":1},
        "seriesId":{"type":"integer","minimum":1},
        "episodeId":{"type":"integer","minimum":1}},
    "oneOf":[
        {"properties":{"source":{"const":"radarr"}},"required":["movieId"],
            "not":{"anyOf":[{"required":["seriesId"]},{"required":["episodeId"]}]}},
        {"properties":{"source":{"const":"sonarr"}},"required":["seriesId","episodeId"],
            "not":{"required":["movieId"]}}
    ]});
    if name == "vision_arr_release_candidates" {
        schema["properties"]["selectionRef"] = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    }
    schema
}

pub(in crate::gateway::mcp) fn parse_selection(mut input: Value) -> Option<(Args, Option<String>)> {
    let choice = match input.as_object_mut()?.remove("selectionRef") {
        None => None,
        Some(Value::String(key)) if valid_key(&key) => Some(key),
        _ => return None,
    };
    Some((parse(input)?, choice))
}

fn valid_key(key: &str) -> bool {
    let valid = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    key.len() == 64 && key.bytes().all(valid)
}

pub(super) fn cache_key(scope: String, choice: Option<&str>) -> String {
    match choice {
        Some(reference) => format!("{scope}:selection:{reference}"),
        None => scope,
    }
}

pub(in crate::gateway) fn reference(scope: &str, row: &Value) -> Option<String> {
    if scope.is_empty() || row["delegationIdentityMatches"] == false {
        return None;
    }
    if row["rejected"] == true && row["comparisonEligible"] == true {
        let reasons = row["rejections"].as_array()?;
        let missing = |r: &Value| r.as_str().is_none_or(|s| s.trim().is_empty());
        if reasons.is_empty() || reasons.iter().any(missing) {
            return None;
        }
        let base = fingerprint(scope, row, &row["quality"])?;
        let evidence = json!(["arr-rejected-review-v1", base, reasons]);
        return Some(digest_token(&evidence.to_string()));
    }
    if row["grabAvailable"] != true || row["rejected"] != false {
        return None;
    }
    if !row["rejections"].as_array().is_some_and(Vec::is_empty) {
        return None;
    }
    fingerprint(scope, row, &row["quality"])
}

pub(in crate::gateway) fn fingerprint(scope: &str, row: &Value, quality: &Value) -> Option<String> {
    let guid = row["guid"].as_str()?;
    let indexer = row["indexerId"].as_u64()?;
    let title = row["title"].as_str()?;
    if guid.trim().is_empty() || indexer == 0 || title.trim().is_empty() {
        return None;
    }
    let identity = json!([
        scope,
        guid,
        indexer,
        title,
        row["size"],
        quality,
        row["indexer"],
        row["languages"],
        row["customFormatScore"],
        row["protocol"]
    ]);
    Some(digest_token(&identity.to_string()))
}

pub(super) fn advertised_codecs(title: &str) -> Vec<&'static str> {
    let mut codecs = Vec::new();
    let lower = title.to_ascii_lowercase();
    for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        let codec = match token {
            "x264" | "h264" | "avc" => "H.264",
            "x265" | "h265" | "hevc" => "HEVC",
            "av1" => "AV1",
            "vp9" => "VP9",
            _ => continue,
        };
        if !codecs.contains(&codec) {
            codecs.push(codec);
        }
    }
    codecs
}

fn score_value(value: &str) -> Option<i32> {
    let n = value.parse::<i32>().ok()?;
    (n.to_string() == value).then_some(n)
}

/// Recognizes only one explicit profile minimum, with a matching numeric score.
pub(super) fn minimum_score(row: &Value) -> Option<i64> {
    if row["rejected"] != true || row["comparisonEligible"] != true {
        return None;
    }
    let [Value::String(reason)] = row["rejections"].as_array()?.as_slice() else {
        return None;
    };
    if reason.len() > 1024 || reason.chars().any(char::is_control) {
        return None;
    }
    let lower = reason.to_ascii_lowercase();
    let (score, limit) = if let Some(scores) = lower.strip_prefix("custom format score ") {
        scores.split_once(" is below minimum ")?
    } else {
        let formats = lower.strip_prefix("custom formats ")?;
        let scores = formats
            .strip_prefix("have score ")
            .or_else(|| formats.split_once(" have score ").map(|(_, tail)| tail))?;
        scores
            .split_once(" below movie's profile minimum ")
            .or_else(|| scores.split_once(" below series profile minimum "))?
    };
    let n = score_value(score)?;
    let minimum = score_value(limit)?;
    (n < minimum && row["customFormatScore"] == n).then_some(i64::from(minimum))
}

// Both ARR providers use this disk-upgrade rejection for an existing file's score.
fn existing_score_blocks(row: &Value) -> bool {
    if row["rejected"] != true || row["comparisonEligible"] != true {
        return false;
    }
    let Some([Value::String(reason)]) = row["rejections"].as_array().map(Vec::as_slice) else {
        return false;
    };
    if reason.len() > 1024 || reason.chars().any(char::is_control) {
        return false;
    }
    let lower = reason.to_ascii_lowercase();
    let score = lower
        .strip_prefix("existing file on disk has a equal or higher custom format score: ")
        .or_else(|| {
            lower.strip_prefix("existing file on disk has an equal or higher custom format score: ")
        })
        .and_then(score_value);
    score
        .zip(row["customFormatScore"].as_i64())
        .is_some_and(|(existing, candidate)| {
            i32::try_from(candidate).is_ok() && i64::from(existing) >= candidate
        })
}

// Numeric policy thresholds from both providers' UpgradeDiskSpecification.
fn disk_score_threshold(row: &Value) -> bool {
    if row["rejected"] != true
        || row["comparisonEligible"] != true
        || row["customFormatScore"]
            .as_i64()
            .is_none_or(|score| i32::try_from(score).is_err())
    {
        return false;
    }
    let Some([Value::String(reason)]) = row["rejections"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let lower = reason.to_ascii_lowercase();
    if let Some(value) = lower.strip_prefix("existing file on disk meets custom format cutoff: ") {
        return score_value(value).is_some();
    }
    lower
        .strip_prefix(
            "existing file on disk has custom format score within custom format score increment: ",
        )
        .and_then(score_value)
        .is_some_and(|increment| increment > 0)
}

/// Display numeric policy evidence without exposing arbitrary custom format names.
/// The opaque selection reference still binds the original provider text.
pub(in crate::gateway) fn override_reasons(row: &Value) -> Value {
    if let Some(minimum) = minimum_score(row) {
        return json!([format!(
            "Custom Format score {} is below minimum {minimum}",
            row["customFormatScore"]
        )]);
    }
    if existing_score_blocks(row) || disk_score_threshold(row) {
        return row["rejections"].clone();
    }
    Value::Null
}

/// Advisory classification only. Unknown or mixed evidence always blocks override.
pub(super) fn rejection_class(row: &Value) -> &'static str {
    if row["rejected"] == false && row["rejections"].as_array().is_some_and(Vec::is_empty) {
        "notRejected"
    } else if !override_reasons(row).is_null() {
        "profileScore"
    } else {
        "blockedOrUnknown"
    }
}

#[test]
fn provider_score_templates_require_a_single_matching_numeric_reason() {
    for profile in ["Movie's", "Series"] {
        let message =
            format!("Custom Formats Demo have score -2 below {profile} profile minimum 5");
        let mut row = json!({"comparisonEligible":true,"rejected":true,
            "customFormatScore":-2,"rejections":[message]});
        assert_eq!(minimum_score(&row), Some(5));
        row["customFormatScore"] = json!(5);
        assert!(minimum_score(&row).is_none());
        row["customFormatScore"] = json!(-2);
        row["rejections"] = json!([message, "Blocked"]);
        assert!(minimum_score(&row).is_none());
    }
}

pub(super) fn rejection_categories(release: &Value) -> Vec<&'static str> {
    let mut categories = Vec::new();
    let reasons = release["rejections"].as_array().into_iter().flatten();
    for reason in reasons.take(20) {
        let text = reason.as_str().unwrap_or_default().to_ascii_lowercase();
        let category = if text.contains("quality") {
            "quality"
        } else if text.contains("language") {
            "language"
        } else if text.contains("custom format") {
            "customFormat"
        } else if text.contains("seed") {
            "seeders"
        } else if text.contains("size") {
            "size"
        } else if text.contains("blocklist") {
            "blocklist"
        } else {
            "other"
        };
        if !categories.contains(&category) {
            categories.push(category);
        }
    }
    categories
}

#[test]
fn rejection_hints_never_echo_provider_messages() {
    let row = json!({"rejections":["Quality rejected","private","unknown"]});
    assert_eq!(rejection_categories(&row), ["quality", "other"]);
}

#[test]
fn exact_selection_never_substitutes_another_candidate() {
    let row = json!({"title":"Demo","grabAvailable":true,"indexerId":4,"guid":"private",
        "rejected":false,"rejections":[],"size":123});
    let key = reference("origin", &row).unwrap();
    let input = json!({"source":"radarr","movieId":1,"selectionRef":key});
    assert!(parse_selection(input.clone()).is_some());
    assert!(parse(input).is_none());
    let data = json!({"releases":[row]});
    let check = |scope, data| scoped_project("radarr", data, scope, Some(&key));
    let result = check("origin", &data);
    assert_eq!(result["selectionMatched"], true);
    assert_eq!(result["releases"][0]["grabAvailable"], true);
    assert_eq!(result["releases"][0]["comparisonEligible"], true);
    assert!(!result.to_string().contains("private"));
    assert_eq!(check("other", &data)["shown"], 0);
    for change in [
        json!({"delegationIdentityMatches":false}),
        json!({"guid":"different"}),
        json!({"size":321}),
        json!({"rejected":true}),
        json!({"rejections":["quality"]}),
        json!({"grabAvailable":false}),
    ] {
        let mut changed = data.clone();
        for (field, value) in change.as_object().unwrap() {
            changed["releases"][0][field] = value.clone();
        }
        let result = scoped_project("radarr", &changed, "origin", Some(&key));
        assert_eq!(result["shown"], 0);
    }
}

#[test]
fn rejected_comparison_binds_all_reasons_and_remains_read_only() {
    let mut row = json!({"title":"Demo","grabAvailable":false,"comparisonEligible":true,
        "guid":"private","indexerId":8,"customFormatScore":-2,"rejected":true,
        "rejections":["Custom Format score -2 is below minimum 5"]});
    let key = reference("origin", &row).unwrap();
    let data = json!({"releases":[row]});
    let view = scoped_project("radarr", &data, "origin", Some(&key));
    assert_eq!(view["selectionMatched"], true);
    let item = &view["releases"][0];
    assert_eq!(item["rejectionClass"], "profileScore");
    assert_eq!(item["grabAvailable"], false);
    assert!(!view.to_string().contains("private"));
    assert_ne!(reference("another", &row).unwrap(), key);
    let reasons = row["rejections"].as_array_mut().unwrap();
    reasons.push(json!("Blocklist"));
    assert_ne!(reference("origin", &row).unwrap(), key);
    assert_eq!(rejection_class(&row), "blockedOrUnknown");
    row["comparisonEligible"] = json!(false);
    assert!(reference("origin", &row).is_none());
}

#[test]
fn unnamed_formats_require_exact_score_and_minimum() {
    let mut row = json!({"comparisonEligible":true,"rejected":true,"customFormatScore":110,
        "rejections":["Custom Formats have score 110 below Movie's profile minimum 150"]});
    assert_eq!(minimum_score(&row), Some(150));
    for reason in [
        "Custom Formats have score 111 below Movie's profile minimum 150",
        "Custom Formats have score 110 below Movie's profile minimum 110",
        "Custom Formats have score 110 below Movie's profile minimum 150; blocked",
        "Existing file on disk has an equal or higher Custom Format score: 109",
    ] {
        row["rejections"] = json!([reason]);
        assert_eq!(rejection_class(&row), "blockedOrUnknown");
    }
}

#[test]
fn disk_custom_format_rejection_requires_consistent_single_provider_reason() {
    let mut row = json!({"comparisonEligible":true,"rejected":true,"customFormatScore":20,
        "rejections":["Existing file on disk has a equal or higher Custom Format score: 30"]});
    assert_eq!(rejection_class(&row), "profileScore");
    assert_eq!(minimum_score(&row), None);
    row["rejections"] =
        json!(["Existing file on disk has an equal or higher Custom Format score: 20"]);
    assert_eq!(rejection_class(&row), "profileScore");
    for reasons in [
        json!(["Existing file on disk has a equal or higher Custom Format score: 19"]),
        json!([
            "Existing file on disk has a equal or higher Custom Format score: 30",
            "Blocklist"
        ]),
        json!(["Release in queue has an equal or higher Custom Format score: 30"]),
        json!(["Custom Format rejected"]),
    ] {
        row["rejections"] = reasons;
        assert_eq!(rejection_class(&row), "blockedOrUnknown");
    }
}

#[test]
fn numeric_disk_thresholds_are_distinct_from_technical_rejections() {
    let mut row = json!({"comparisonEligible":true,"rejected":true,"customFormatScore":20,
        "rejections":["Existing file on disk meets Custom Format cutoff: 30"]});
    assert_eq!(rejection_class(&row), "profileScore");
    row["rejections"] = json!([
        "Existing file on disk has Custom Format score within Custom Format score increment: 5"
    ]);
    assert_eq!(rejection_class(&row), "profileScore");
    for suffix in ["0", "-1", "+1", "01", "2147483648", "1 "] {
        let prefix =
            "Existing file on disk has Custom Format score within Custom Format score increment: ";
        row["rejections"] = json!([format!("{prefix}{suffix}")]);
        assert_eq!(rejection_class(&row), "blockedOrUnknown");
    }
    row["rejections"] = json!(["Existing file on disk meets Custom Format cutoff: unknown"]);
    assert_eq!(rejection_class(&row), "blockedOrUnknown");
    row["rejections"] = json!([
        "Existing file on disk meets Custom Format cutoff: 30",
        "Blocklist"
    ]);
    assert_eq!(rejection_class(&row), "blockedOrUnknown");
}

#[test]
fn named_format_evidence_never_echoes_arbitrary_labels() {
    let row = json!({"comparisonEligible":true,"rejected":true,"customFormatScore":-2,
        "rejections":["Custom Formats private-label have score -2 below Series profile minimum 5"]});
    assert_eq!(
        override_reasons(&row),
        json!(["Custom Format score -2 is below minimum 5"])
    );
    assert!(!override_reasons(&row).to_string().contains("private-label"));
}
