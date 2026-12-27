//! Conservative audio evidence; language codes do not establish dubbing variants.
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub(super) fn assessment(raw: Option<&Value>) -> Value {
    let raw = raw.and_then(Value::as_str).unwrap_or_default();
    let mut vff = None;
    let mut vfq = None;
    let mut original = None;
    let mut codes = BTreeSet::new();
    let mut unknown = false;
    for part in raw
        .split(['/', ',', ';', '|'])
        .filter(|p| !p.trim().is_empty())
    {
        let code = match part.trim().to_ascii_lowercase().as_str() {
            "vff" => {
                vff = Some(true);
                "fr"
            }
            "vfq" => {
                vfq = Some(true);
                "fr"
            }
            "vo" => {
                original = Some(true);
                unknown = true;
                continue;
            }
            "fr" | "fra" | "fre" | "french" => "fr",
            "en" | "eng" | "english" => "en",
            "ja" | "jpn" | "japanese" => "ja",
            "es" | "spa" | "spanish" => "es",
            "de" | "deu" | "ger" | "german" => "de",
            "it" | "ita" | "italian" => "it",
            "ko" | "kor" | "korean" => "ko",
            "zh" | "zho" | "chi" | "chinese" => "zh",
            _ => {
                unknown = true;
                continue;
            }
        };
        codes.insert(code);
    }
    let complete = !unknown && !codes.is_empty();
    let multi = if codes.len() > 1 {
        Some(true)
    } else {
        complete.then_some(false)
    };
    let french = if codes.contains("fr") {
        Some(true)
    } else {
        complete.then_some(false)
    };
    json!({"coverage":if complete {"recognized"} else if codes.is_empty() {"unknown"} else {"partial"},
        "source":"arrMediaInfo","languages":codes,"multi":multi,"french":french,
        "vff":vff,"vfq":vfq,"originalVersion":original})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_does_not_infer_dubbing_or_original_version() {
        let result = assessment(Some(&json!("fra/eng")));
        assert_eq!(result["multi"], true);
        assert_eq!(result["french"], true);
        assert!(result["vff"].is_null());
        assert!(result["originalVersion"].is_null());
        let result = assessment(Some(&json!("eng/und")));
        assert!(result["french"].is_null());
        assert!(result["multi"].is_null());
        assert_eq!(result["coverage"], "partial");
    }
}
