//! Server-bound release review. A decision cannot dispatch a grab.
use super::*;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "source", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Selection {
    Radarr {
        #[serde(rename = "movieId")]
        movie_id: u64,
        #[serde(rename = "selectionRef")]
        reference: String,
    },
    Sonarr {
        #[serde(rename = "seriesId")]
        series_id: u64,
        #[serde(rename = "episodeId")]
        episode_id: u64,
        #[serde(rename = "selectionRef")]
        reference: String,
    },
}

pub(super) fn scope(
    origin: &str,
    source: &str,
    parent: u64,
    item: u64,
    settings: &crate::models::RadarrSettings,
) -> String {
    let target = digest_token(&format!("{}\0{}", settings.url, settings.api_key));
    format!("{origin}:{source}:{parent}:{item}:{target}")
}

impl Selection {
    /// Checks the complete media identity and opaque comparison reference.
    pub(super) fn valid(&self) -> bool {
        let (valid, key) = match self {
            Self::Radarr {
                movie_id,
                reference,
            } => (*movie_id > 0, reference),
            Self::Sonarr {
                series_id,
                episode_id,
                reference,
            } => (*series_id > 0 && *episode_id > 0, reference),
        };
        valid
            && key.len() == 64
            && key
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }

    /// Requires current library access in addition to the proposal scope.
    pub(super) fn allowed(&self, settings: &GatewaySettings, origin: &str) -> bool {
        settings.keys.iter().any(|key| {
            key.id == origin && !key.revoked && key.scopes.iter().any(|s| s == "libraries")
        })
    }
}

/// Uses provider metadata instead of accepting an assistant's display title.
pub(super) fn bind(
    input: &mut proposal::ProposalInput,
    row: Option<Value>,
) -> Result<(), ApiError> {
    let invalid = || error(StatusCode::CONFLICT, "Sélection ARR non vérifiée");
    let row = row.ok_or_else(invalid)?;
    let selection = input.release.as_ref().ok_or_else(invalid)?;
    let (label, reference) = match selection {
        Selection::Radarr {
            movie_id,
            reference,
        } => (format!("Radarr #{movie_id}"), reference),
        Selection::Sonarr {
            series_id,
            episode_id,
            reference,
        } => (format!("Sonarr #{series_id}/{episode_id}"), reference),
    };
    if row["selectionRef"].as_str() != Some(reference.as_str()) || row["arrRejected"] != false {
        return Err(invalid());
    }
    if let Some(required) = &input.constraints {
        if !required.matches(&row) {
            return Err(invalid());
        }
    }
    let title = row["title"].as_str().ok_or_else(invalid)?;
    let display = format!("{label} — {title}");
    let unsafe_title = display.chars().count() > 180 || display.chars().any(char::is_control);
    if title.trim().is_empty() || unsafe_title {
        return Err(invalid());
    }
    input.title = display;
    input.consequences = "Examen uniquement. Aucun téléchargement automatique.".into();
    Ok(())
}

#[test]
fn review_is_bound_to_the_actual_candidate() {
    let data = json!({"kind":"quality_review","title":"Other","justification":"Review",
        "consequences":"Untrusted","release":{"source":"radarr","movieId":42,
        "selectionRef":"sample"}});
    let mut input: proposal::ProposalInput = serde_json::from_value(data.clone()).unwrap();
    let mut row = json!({"title":"Demo","selectionRef":"wrong","arrRejected":false});
    assert!(bind(&mut input, Some(row.clone())).is_err());
    row["selectionRef"] = json!("sample");
    bind(&mut input, Some(row)).unwrap();
    assert_eq!(input.title, "Radarr #42 — Demo");
    let mut wrong = data;
    wrong["kind"] = json!("storage_review");
    let other: proposal::ProposalInput = serde_json::from_value(wrong).unwrap();
    assert!(other.normalize().is_none());
}

/// Optional requirements apply to advertised metadata only.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Constraints {
    quality: Option<String>,
    indexer: Option<String>,
    codec: Option<String>,
    language: Option<String>,
    max_bytes: Option<u64>,
}

impl Constraints {
    fn matches(&self, row: &Value) -> bool {
        let exact = |name: &str, value: &Value| {
            !name.trim().is_empty() && name.len() <= 100 && value.as_str() == Some(name)
        };
        if let Some(name) = &self.quality {
            if !exact(name, &row["qualityName"]) {
                return false;
            }
        }
        if let Some(name) = &self.indexer {
            if !exact(name, &row["indexerName"]) {
                return false;
            }
        }
        if let Some(codec) = &self.codec {
            if codec.is_empty() || row["advertisedVideoCodecs"] != json!([codec]) {
                return false;
            }
        }
        if let Some(name) = &self.language {
            let Some(languages) = row["arrReportedLanguages"].as_array() else {
                return false;
            };
            if !languages.iter().any(|entry| exact(name, &entry["name"])) {
                return false;
            }
        }
        self.max_bytes.is_none_or(|limit| {
            row["sizeBytes"]
                .as_u64()
                .is_some_and(|size| size > 0 && size <= limit)
        })
    }
}

pub(super) fn schema() -> Value {
    let name = json!({"type":"string","minLength":1,"maxLength":100});
    json!({"type":"object","additionalProperties":false,
        "description":"Exact advertised values from the candidate. Unknown or conflicting evidence blocks proposal. Never certifies actual file tracks.",
        "properties":{"quality":name,"indexer":name,"codec":name,"language":name,
            "maxBytes":{"type":"integer","minimum":1}}})
}

#[test]
fn strict_metadata_constraints_never_guess_unknown_values() {
    let required: Constraints = serde_json::from_value(json!({
        "quality":"HD","indexer":"Example","codec":"AV1","language":"French","maxBytes":100
    }))
    .unwrap();
    let mut row = json!({"qualityName":"HD","indexerName":"Example",
        "advertisedVideoCodecs":["AV1"],"arrReportedLanguages":[{"name":"French"}],
        "sizeBytes":100});
    assert!(required.matches(&row));
    for field in row.as_object().unwrap().keys() {
        let mut incomplete = row.clone();
        incomplete[field] = Value::Null;
        assert!(!required.matches(&incomplete));
    }
    row["advertisedVideoCodecs"] = json!(["AV1", "HEVC"]);
    assert!(!required.matches(&row));
}
