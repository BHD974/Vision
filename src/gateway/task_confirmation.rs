//! Single-use administrator confirmations for a specific Download Station task.
use super::*;
use crate::storage::json_file::JsonFile;
use aes_gcm::aead::{rand_core::RngCore, OsRng};

const LIFETIME: u64 = 120;
const LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Pause,
    Resume,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Preview,
    Unknown,
    Accepted,
    Verified,
    Closed,
}

#[derive(Serialize, Deserialize)]
struct Record {
    task: String,
    action: Action,
    expires: u64,
    token_hash: String,
    stage: Stage,
    #[serde(default)]
    review: Option<Review>,
}

fn journal(c: &Shared) -> JsonFile<Vec<Record>> {
    JsonFile::new(c.gateway.file.with_file_name("station-confirmations.json"))
}

fn unavailable() -> ApiError {
    error(StatusCode::SERVICE_UNAVAILABLE, "Suivi DSM indisponible")
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Confirmation DSM invalide ou expirée")
}

/// Issues a short-lived challenge. A new preview invalidates the previous one.
pub(crate) async fn prepare(c: &Shared, task: &str, action: Action) -> Result<Value, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let file = journal(c);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    let now = crate::security::session::now();
    records.retain(|r| {
        matches!(r.stage, Stage::Unknown | Stage::Accepted) || (r.expires > now && r.task != task)
    });
    if records.len() >= LIMIT || records.iter().any(|r| r.task == task) {
        return Err(conflict());
    }
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let token = format!("{:032x}", u128::from_le_bytes(bytes));
    let expires = now.saturating_add(LIFETIME);
    records.push(Record {
        task: task.to_owned(),
        action,
        expires,
        token_hash: digest_token(&token),
        stage: Stage::Preview,
        review: None,
    });
    file.save(&records).await.map_err(|_| unavailable())?;
    Ok(json!({"taskRef":task,"action":action,"expiresAt":expires,"confirmation":token}))
}

/// Stores an uncertain outcome before dispatch. Records a matching receipt separately.
pub(crate) async fn transition(
    c: &Shared,
    task: &str,
    action: Action,
    token: &str,
    accepted: bool,
) -> Result<(), ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let file = journal(c);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    let now = crate::security::session::now();
    let hash = digest_token(token);
    let item = records
        .iter_mut()
        .find(|r| r.task == task && r.action == action && r.token_hash == hash)
        .ok_or_else(conflict)?;
    match (item.stage, accepted) {
        (Stage::Preview, false) if now < item.expires => {
            item.stage = Stage::Unknown;
            item.expires = now.saturating_add(LIFETIME);
        }
        (Stage::Unknown, true) => {
            item.review = None;
            item.stage = Stage::Accepted;
        }
        _ => return Err(conflict()),
    }
    file.save(&records).await.map_err(|_| unavailable())
}

#[tokio::test]
async fn confirmation_is_bound_and_consumed_across_restart() {
    let dir = std::env::temp_dir().join(format!("station-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let data = prepare(&c, "one", Action::Pause).await.unwrap();
    let token = data["confirmation"].as_str().unwrap();
    let reserve = |action| transition(&c, "one", action, token, false);
    assert!(reserve(Action::Resume).await.is_err());
    let (a, b) = tokio::join!(reserve(Action::Pause), reserve(Action::Pause));
    assert_ne!(a.is_ok(), b.is_ok());
    let other = crate::router_tests::test_state(&dir);
    let replay = transition(&other, "one", Action::Pause, token, false);
    assert!(replay.await.is_err());
    assert!(prepare(&other, "one", Action::Pause).await.is_err());
    let file = journal(&other);
    let mut records = file.load_or_default().await.unwrap();
    records[0].expires = 0;
    file.save(&records).await.unwrap();
    assert!(prepare(&other, "one", Action::Pause).await.is_err());
    assert!(pending(&other, "one").await.unwrap().is_none());
    transition(&other, "one", Action::Pause, token, true)
        .await
        .unwrap();
    let (action, hash) = pending(&c, "one").await.unwrap().unwrap();
    assert_eq!(action, Action::Pause);
    assert!(prepare(&c, "one", Action::Resume).await.is_err());
    assert!(reconcile(&c, "one", "stale").await.is_err());
    reconcile(&c, "one", &hash).await.unwrap();
    assert!(reconcile(&c, "one", &hash).await.is_err());
    assert!(prepare(&c, "one", Action::Resume).await.is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Matches the receipt from a synchronous confirmation.
pub(crate) async fn finish(c: &Shared, task: &str, token: &str) -> Result<(), ApiError> {
    reconcile(c, task, &digest_token(token)).await
}

/// Captures an accepted attempt before a fresh, complete DSM lookup.
pub(crate) async fn pending(c: &Shared, task: &str) -> Result<Option<(Action, String)>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let records = journal(c)
        .load_or_default()
        .await
        .map_err(|_| unavailable())?;
    Ok(records
        .into_iter()
        .find(|r| r.task == task && r.stage == Stage::Accepted)
        .map(|r| (r.action, r.token_hash)))
}

/// Consumes only the exact receipt observed before the network read.
pub(crate) async fn reconcile(c: &Shared, task: &str, hash: &str) -> Result<(), ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let file = journal(c);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    let item = records
        .iter_mut()
        .find(|r| r.task == task && r.stage == Stage::Accepted && r.token_hash == hash)
        .ok_or_else(conflict)?;
    item.stage = Stage::Verified;
    file.save(&records).await.map_err(|_| unavailable())
}

#[derive(Serialize, Deserialize)]
struct Review {
    hash: String,
    expires: u64,
    state: String,
}

fn reviewable(item: &Record, now: u64) -> bool {
    matches!(item.stage, Stage::Unknown | Stage::Accepted) && item.expires <= now
}

/// Lists only attempts past the dispatch grace period.
pub(crate) async fn unresolved(c: &Shared) -> Result<Vec<String>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let records = journal(c)
        .load_or_default()
        .await
        .map_err(|_| unavailable())?;
    let now = crate::security::session::now();
    Ok(records
        .into_iter()
        .filter(|item| reviewable(item, now))
        .map(|item| item.task)
        .collect())
}

/// Requires two matching fresh DSM reads and a single-use manual inspection challenge.
pub(crate) async fn review(
    c: &Shared,
    task: &str,
    state: &str,
    close: Option<&str>,
) -> Result<Value, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let file = journal(c);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    let now = crate::security::session::now();
    let item = records
        .iter_mut()
        .find(|r| r.task == task && reviewable(r, now))
        .ok_or_else(conflict)?;
    if state.trim().is_empty() {
        return Err(conflict());
    }
    let result = if let Some(token) = close {
        let prompt = item.review.take().ok_or_else(conflict)?;
        if prompt.expires <= now || prompt.hash != digest_token(token) || prompt.state != state {
            return Err(conflict());
        }
        item.stage = Stage::Closed;
        item.expires = now.saturating_add(LIFETIME);
        json!({"taskRef":task,"closed":true,"verified":false,"dispatched":false})
    } else {
        let mut bytes = [0u8; 16];
        OsRng.fill_bytes(&mut bytes);
        let token = format!("{:032x}", u128::from_le_bytes(bytes));
        let expires = now.saturating_add(LIFETIME);
        item.review = Some(Review {
            hash: digest_token(&token),
            expires,
            state: state.into(),
        });
        json!({"taskRef":task,"action":item.action,"state":state,
            "reviewToken":token,"expiresAt":expires})
    };
    file.save(&records).await.map_err(|_| unavailable())?;
    Ok(result)
}

#[tokio::test]
async fn manual_closure_never_dispatches_or_reuses_the_original_confirmation() {
    let dir = std::env::temp_dir().join(format!("station-close-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let data = prepare(&c, "one", Action::Pause).await.unwrap();
    let token = data["confirmation"].as_str().unwrap();
    transition(&c, "one", Action::Pause, token, false)
        .await
        .unwrap();
    assert!(review(&c, "one", "paused", None).await.is_err());
    let file = journal(&c);
    let mut records = file.load_or_default().await.unwrap();
    records[0].expires = 0;
    file.save(&records).await.unwrap();
    let prompt = review(&c, "one", "paused", None).await.unwrap();
    let close = prompt["reviewToken"].as_str();
    assert!(review(&c, "one", "waiting", close).await.is_err());
    assert!(review(&c, "two", "paused", close).await.is_err());
    assert!(review(&c, "one", "paused", Some(token)).await.is_err());
    let result = review(&c, "one", "paused", close).await.unwrap();
    assert_eq!(result["dispatched"], false);
    assert_eq!(result["verified"], false);
    assert!(review(&c, "one", "paused", close).await.is_err());
    assert!(prepare(&c, "one", Action::Resume).await.is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}
