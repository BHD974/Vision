//! Single-task controls on the protected administrator router.
use super::*;
use crate::gateway::task_confirmation::{finish, pending, prepare, reconcile, transition, Action};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Preview {
    task_ref: String,
    action: Option<Action>,
    review: Option<bool>,
    close: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Confirm {
    task_ref: String,
    action: Action,
    confirmation: String,
    confirm: bool,
}

pub(super) fn reference(settings: &Settings, task: &Task) -> Option<String> {
    let id = task.id.as_deref()?;
    let valid = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    if id.is_empty() || id.len() > 128 || !id.bytes().all(valid) || task.title.trim().is_empty() {
        return None;
    }
    let identity = json!([settings.url, settings.username, id, task.title, task.size]);
    let hash = Sha256::digest(identity.to_string().as_bytes());
    Some(crate::security::crypto::lower_hex(&hash))
}

fn eligible(status: &str, action: Action) -> bool {
    matches!(
        (status, action),
        ("downloading" | "waiting", Action::Pause) | ("paused", Action::Resume)
    )
}

async fn settings(c: &Shared) -> Result<Settings, ApiError> {
    SETTINGS
        .load::<Settings>(c)
        .await?
        .ok_or_else(|| invalid("Download Station non configuré"))
}

async fn lookup(session: &Session, config: &Settings, key: &str) -> Result<Task, ApiError> {
    let (state, tasks) = pagination::collect(session).await;
    let mut matching = tasks
        .into_iter()
        .filter(|task| reference(config, task).as_deref() == Some(key));
    let task = matching
        .next()
        .ok_or_else(|| invalid("Tâche DSM absente"))?;
    if state != "ok" || matching.next().is_some() {
        return Err(invalid("Liste DSM incomplète ou ambiguë"));
    }
    Ok(task)
}

/// Returns the actual administrator-visible task, never an assistant-supplied label.
pub(super) async fn preview(
    State(c): State<Shared>,
    Json(input): Json<Preview>,
) -> Result<Json<Value>, ApiError> {
    let attempt = pending(&c, &input.task_ref).await?;
    let config = settings(&c).await?;
    let session = Session::connect(&c, &config).await?;
    let result = lookup(&session, &config, &input.task_ref).await;
    session.logout().await;
    let task = result?;
    if input.review == Some(true) && input.action.is_none() {
        let close = input.close.as_deref();
        let key = &input.task_ref;
        let read = crate::gateway::task_confirmation::review(&c, key, &task.status, close);
        let mut data = read.await?;
        data["title"] = json!(task.title);
        return Ok(Json(data));
    }
    if input.close.is_some() || input.review.is_some() {
        return Err(invalid("Contrôle DSM incompatible"));
    }
    let requested = input.action.ok_or_else(|| invalid("Action DSM absente"))?;
    if let Some((action, hash)) = attempt {
        if observed(action, Some(&task.status)) {
            reconcile(&c, &input.task_ref, &hash).await?;
        }
    }
    if !eligible(&task.status, requested) {
        return Err(invalid("État DSM incompatible"));
    }
    let mut data = prepare(&c, &input.task_ref, requested).await?;
    data["title"] = json!(task.title);
    data["state"] = json!(task.status);
    Ok(Json(data))
}

fn observed(action: Action, state: Option<&str>) -> bool {
    matches!(
        (action, state),
        (Action::Pause, Some("paused")) | (Action::Resume, Some("downloading" | "waiting"))
    )
}

fn accepted_task(receipt: &Value, id: &str) -> bool {
    let Some(rows) = receipt.as_array() else {
        return false;
    };
    rows.len() == 1 && rows[0]["id"] == id && rows[0].get("error").is_none_or(|code| code == 0)
}

#[test]
fn receipt_rejects_wrong_tasks_and_per_task_errors() {
    assert!(accepted_task(&json!([{"id":"a","error":0}]), "a"));
    assert!(!accepted_task(&json!([{"id":"b"}]), "a"));
    assert!(!accepted_task(&json!([{"id":"a","error":105}]), "a"));
    assert!(!accepted_task(&json!([{"id":"a"},{"id":"b"}]), "a"));
}

async fn dispatch(
    c: &Shared,
    session: &Session,
    config: &Settings,
    input: Confirm,
) -> Result<Json<Value>, ApiError> {
    let key = input.task_ref.as_str();
    let task = lookup(session, config, key).await?;
    if !eligible(&task.status, input.action) {
        return Err(invalid("État DSM modifié"));
    }
    let id = task
        .id
        .ok_or_else(|| invalid("Tâche DSM sans identifiant"))?;
    let method = match input.action {
        Action::Pause => "pause",
        Action::Resume => "resume",
    };
    let token = input.confirmation.as_str();
    transition(c, key, input.action, token, false).await?;
    let receipt = session.task::<Value>(method, &[("id", &id)]).await;
    let accepted = matches!(&receipt, Ok(Some(data)) if accepted_task(data, &id));
    if accepted {
        transition(c, key, input.action, token, true).await?;
    }
    let refreshed = lookup(session, config, key).await.ok();
    let state = refreshed.as_ref().map(|task| task.status.as_str());
    let verified = accepted && observed(input.action, state);
    if verified {
        finish(c, key, token).await?;
    }
    Ok(Json(json!({"taskRef":key,"receiptConfirmed":accepted,
        "state":state,"verified":verified,"outcomeUnknown":!verified})))
}

/// Requires a one-time preview token and explicit session confirmation.
pub(super) async fn confirm(
    State(c): State<Shared>,
    Json(input): Json<Confirm>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || input.confirmation.len() != 32 || input.task_ref.len() != 64 {
        return Err(invalid("Confirmation DSM requise"));
    }
    let config = settings(&c).await?;
    let session = Session::connect(&c, &config).await?;
    let result = dispatch(&c, &session, &config, input).await;
    session.logout().await;
    result
}

#[test]
fn no_delete_or_bulk_control() {
    let input = json!({"taskRef":"x","action":"delete"});
    assert!(serde_json::from_value::<Preview>(input).is_err());
    let config = Settings {
        url: "https://example.invalid".into(),
        username: "test".into(),
        password: "example".into(),
        destinations: vec![],
    };
    let row = json!({"id":"a,b","title":"Demo","size":1,"status":"paused"});
    let task: Task = serde_json::from_value(row).unwrap();
    assert!(reference(&config, &task).is_none());
    assert!(eligible("paused", Action::Resume));
    assert!(!eligible("paused", Action::Pause));
    assert!(!eligible("finished", Action::Resume));
    assert!(!observed(Action::Pause, Some("downloading")));
    assert!(!observed(Action::Resume, None));
    assert!(observed(Action::Pause, Some("paused")));
}
