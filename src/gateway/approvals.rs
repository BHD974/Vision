//! Persistent approval inbox; all decisions remain inert.
use super::{auth::GrantedOrigin, proposal::*, *};
use crate::storage::json_file::JsonFile;
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use axum::Extension;

const TTL: u64 = 86_400;
const MAX_RECORDS: usize = 2000;

fn file(c: &Shared) -> JsonFile<Vec<Proposal>> {
    JsonFile::new(c.gateway.file.with_file_name("human-approvals.json"))
}

fn storage_error() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Historique des approbations indisponible",
    )
}

async fn load(c: &Shared, now: u64) -> Result<Vec<Proposal>, ApiError> {
    let mut records: Vec<Proposal> = file(c)
        .load_or_default()
        .await
        .map_err(|_| storage_error())?;
    for item in &mut records {
        item.expire(now);
    }
    Ok(records)
}

// Preserve pending proposals; discard oldest terminal records only when necessary.
fn make_room(records: &mut Vec<Proposal>, limit: usize) -> bool {
    if records.len() < limit {
        return true;
    }
    let needed = records.len() - limit + 1;
    if records
        .iter()
        .filter(|item| item.status != ProposalStatus::Pending)
        .count()
        < needed
    {
        return false;
    }
    let mut remaining = needed;
    records.retain(|item| {
        if remaining > 0 && item.status != ProposalStatus::Pending {
            remaining -= 1;
            false
        } else {
            true
        }
    });
    true
}

/// Accepts an authenticated external proposal, not an integration action.
pub(super) async fn propose(
    State(c): State<Shared>,
    Extension(origin): Extension<GrantedOrigin>,
    Json(input): Json<ProposalInput>,
) -> Result<Json<Value>, ApiError> {
    let input = input
        .normalize()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Proposition invalide"))?;
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let mut records = load(&c, now).await?;
    if records.iter().any(|item| {
        item.status == ProposalStatus::Pending
            && item.input.kind == input.kind
            && item.input.title.to_lowercase() == input.title.to_lowercase()
    }) {
        return Err(error(StatusCode::CONFLICT, "Proposition déjà en attente"));
    }
    if !make_room(&mut records, MAX_RECORDS) {
        return Err(error(
            StatusCode::CONFLICT,
            "Historique des propositions plein",
        ));
    }
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let item = Proposal {
        id: format!("{:032x}", u128::from_le_bytes(random)),
        origin: origin.0,
        input,
        created_at: now,
        expires_at: now.saturating_add(TTL),
        status: ProposalStatus::Pending,
        decided_at: None,
    };
    records.push(item.clone());
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    Ok(Json(json!({"proposal":item,"executionAllowed":false})))
}

/// Lists the durable inbox for an authenticated human.
pub(crate) async fn list(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let records = load(&c, crate::security::session::now()).await?;
    Ok(Json(
        json!({"proposals":records.into_iter().rev().collect::<Vec<_>>()}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    status: ProposalStatus,
}

/// Records a terminal human decision without invoking any integration.
pub(crate) async fn decide(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let mut records = load(&c, now).await?;
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    if !item.decide(input.status, now) {
        return Err(error(StatusCode::CONFLICT, "Décision impossible"));
    }
    let result = item.clone();
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    Ok(Json(json!({"proposal":result,"executionAllowed":false})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, status: ProposalStatus) -> Proposal {
        Proposal {
            id: id.into(),
            origin: "test".into(),
            input: ProposalInput {
                kind: ProposalKind::FilmAdd,
                title: id.into(),
                justification: "Test".into(),
                consequences: "Aucune".into(),
            },
            created_at: 1,
            expires_at: 2,
            status,
            decided_at: None,
        }
    }

    #[test]
    fn capacity_preserves_pending_and_removes_oldest_terminal() {
        let mut records = vec![
            record("pending", ProposalStatus::Pending),
            record("old", ProposalStatus::Approved),
            record("new", ProposalStatus::Refused),
        ];
        assert!(make_room(&mut records, 3));
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].id, "pending");
        assert_eq!(records[1].id, "new");
    }

    #[test]
    fn capacity_refuses_to_remove_pending_records() {
        let mut records = vec![record("pending", ProposalStatus::Pending)];
        let before = records.clone();
        assert!(!make_room(&mut records, 1));
        assert_eq!(records, before);
    }
}
