//! Durable administrator review is evidence, not execution authority.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::gateway::approvals) struct Review {
    attempt_ref: String,
    observation: Observation,
    reviewed_at: u64,
}

pub(in crate::gateway::approvals) type Reviews = BTreeMap<String, Review>;

fn journal(c: &Shared) -> JsonFile<Reviews> {
    JsonFile::new(c.gateway.file.with_file_name("approval-reviews.json"))
}

fn snapshot_ref(item: &Proposal) -> String {
    digest_token(&json!(item).to_string())
}

pub(super) fn reference(item: &Proposal, settings: &crate::models::RadarrSettings) -> String {
    digest_token(&json!([snapshot_ref(item), settings.url, settings.api_key]).to_string())
}

pub(in crate::gateway::approvals) async fn load_reviews(c: &Shared) -> Result<Reviews, ApiError> {
    let records = journal(c)
        .load_or_default()
        .await
        .map_err(|_| storage_error())?;
    if records.len() > MAX_RECORDS {
        return Err(storage_error());
    }
    Ok(records)
}

/// Projects matching historical inspection evidence, never provider configuration.
pub(in crate::gateway::approvals) fn project(item: &Proposal, records: &Reviews) -> Value {
    records
        .get(&item.id)
        .filter(|saved| saved.attempt_ref == snapshot_ref(item))
        .map_or(Value::Null, |saved| {
            json!({"observation":saved.observation,"reviewedAt":saved.reviewed_at,
                "source":"vision_session","retryAllowed":false,"causationVerified":false,
                "completionVerified":false,"historicalInstallationVerified":false,
                "requestFormatVerified":false})
        })
}

/// Writes only the review document while the caller holds the approval lock.
pub(super) async fn save(
    c: &Shared,
    item: &Proposal,
    observation: Observation,
) -> Result<Value, ApiError> {
    let mut records = load_reviews(c).await?;
    if !records.contains_key(&item.id) && records.len() >= MAX_RECORDS {
        return Err(storage_error());
    }
    records.insert(
        item.id.clone(),
        Review {
            attempt_ref: snapshot_ref(item),
            observation,
            reviewed_at: crate::security::session::now(),
        },
    );
    journal(c)
        .save(&records)
        .await
        .map_err(|_| storage_error())?;
    Ok(project(item, &records))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Confirmation {
    confirmed: bool,
    review_ref: String,
    pub(super) expected: Observation,
}

impl Confirmation {
    pub(super) fn matches(&self, reference: &str) -> bool {
        self.confirmed && self.review_ref == reference
    }
}

/// Records explicit administrator review only after a fresh matching provider read.
pub(super) async fn confirm(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Confirmation>,
) -> Result<Json<Value>, ApiError> {
    inspect_inner(&c, &id, Some(input)).await
}
