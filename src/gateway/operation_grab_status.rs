//! Single-use release acceptance in the same atomic document as pending challenges.
use super::*;
use approvals::release::delegated;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::Instrument;

pub(super) const MAX_HISTORY: usize = 256;
const RETENTION: u64 = 24 * 60 * 60;
const SEND_LIMIT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Phase {
    Accepted,
    Refused,
}

pub(super) fn consumed(record: &Record) -> bool {
    matches!(record.provider_evidence, Some(Evidence::Consumed(_)))
}

pub(super) fn retain(record: &Record, now: u64) -> bool {
    if consumed(record) {
        now < record.created_at.saturating_add(RETENTION)
    } else {
        now < record.expires_at
    }
}

pub(super) fn at_capacity(records: &[Record], origin: &GrantedOrigin) -> bool {
    let pending = records.iter().filter(|item| !consumed(item));
    pending.clone().count() >= MAX_RECORDS
        || pending.filter(|item| item.origin == origin.0).count() >= MAX_PER_ORIGIN
}

pub(in crate::gateway) fn forced(intent: &Operation) -> Result<bool, ApiError> {
    match intent {
        Operation::ReleaseGrab {
            accept_profile_score,
            ..
        } => Ok(*accept_profile_score),
        _ => Err(invalid_confirmation()),
    }
}

pub(in crate::gateway) async fn authorized(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    forced: bool,
) -> bool {
    let settings = c.gateway.settings.read().await;
    delegated::allowed(&settings, origin, credential, forced)
}

fn sign(record: &mut Record, credential: &GrantedCredential, phase: Phase) -> Result<(), ApiError> {
    record.provider_evidence = Some(Evidence::Consumed(phase));
    record.mac = credential
        .confirmation_mac(&record.signed_bytes()?)
        .ok_or_else(unavailable)?;
    Ok(())
}

pub(super) fn accept(
    records: &mut Vec<Record>,
    record: &Record,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    settings: &GatewaySettings,
    now: u64,
) -> Result<(), ApiError> {
    if !matches!(record.intent, Operation::ReleaseGrab { .. }) {
        return Ok(());
    }
    let override_requested = forced(&record.intent)?;
    if !matches!(record.provider_evidence, Some(Evidence::Release(_)))
        || !delegated::allowed(settings, origin, credential, override_requested)
    {
        return Err(denied());
    }
    records.retain(|entry| retain(entry, now));
    if records.iter().filter(|entry| consumed(entry)).count() >= MAX_HISTORY {
        return Err(unavailable());
    }
    let mut marker = Record {
        id: record.id.clone(),
        origin: record.origin.clone(),
        intent: record.intent.clone(),
        provider_evidence: None,
        installation_binding: record.installation_binding.clone(),
        created_at: record.created_at,
        expires_at: record.expires_at,
        mac: Vec::new(),
    };
    sign(&mut marker, credential, Phase::Accepted)?;
    records.push(marker);
    Ok(())
}

pub(super) fn file(gateway: &GatewayState) -> JsonFile<Vec<Record>> {
    JsonFile::new(gateway.file.with_file_name("gateway-confirmations.json"))
}

async fn load(c: &Shared) -> Result<Vec<Record>, ApiError> {
    let records = file(&c.gateway)
        .load_or_default()
        .await
        .map_err(|_| unavailable())?;
    validate_records(&records)?;
    Ok(records)
}

fn authentic(record: &Record, origin: &GrantedOrigin, credential: &GrantedCredential) -> bool {
    consumed(record) && record.matches(origin, credential, &record.intent, record.created_at)
}

async fn refuse(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    id: &str,
) -> Result<(), ApiError> {
    let _guard = c.gateway.confirmation_lock.lock().await;
    let mut records = load(c).await?;
    let marker = records
        .iter_mut()
        .find(|r| r.id == id && authentic(r, origin, credential))
        .ok_or_else(unavailable)?;
    sign(marker, credential, Phase::Refused)?;
    file(&c.gateway)
        .save(&records)
        .await
        .map_err(|_| unavailable())
}

pub(super) fn prepared(result: &Value, elapsed: Duration) {
    if result["intent"]["operation"] == "release_grab" {
        if let Some(id) = result["confirmation_id"].as_str() {
            let elapsed_ms = elapsed.as_millis() as u64;
            tracing::info!(operation = %id, elapsed_ms, "ARR release prepared");
        }
    }
}

pub(super) async fn dispatch(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    proof: Consent,
) -> Result<Value, ApiError> {
    let id = proof.id.clone();
    let started = Instant::now();
    let reserved = Arc::new(AtomicBool::new(false));
    let attempt = async {
        let binding = installation_binding(c, credential, &proof.intent).await?;
        if proof.binding != binding {
            return Err(invalid_confirmation());
        }
        delegated::send(c, origin, credential, proof, reserved.clone()).await
    };
    let span = tracing::info_span!("arr_dispatch", operation = %id);
    let result = tokio::time::timeout(SEND_LIMIT, attempt.instrument(span)).await;
    let crossed = reserved.load(Ordering::Acquire);
    tracing::info!(
        operation = %id,
        reserved = crossed,
        elapsed_ms = started.elapsed().as_millis() as u64,
        timed_out = result.is_err(),
        "ARR confirmation"
    );
    if !crossed {
        refuse(c, origin, credential, &id).await?;
    }
    result.unwrap_or_else(|_| {
        Err((
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error":"Délai ARR dépassé","confirmation_id":id,
                "dispatchReserved":crossed,"retryAllowed":false})),
        ))
    })
}

pub(super) async fn status(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    id: &str,
) -> Result<Value, ApiError> {
    let missing = match approvals::delegated_status(c, origin, credential, id).await {
        Err(e) if e.0 == StatusCode::NOT_FOUND => e,
        result => return result,
    };
    let records = {
        let _guard = c.gateway.confirmation_lock.lock().await;
        load(c).await?
    };
    let now = crate::security::session::now();
    let Some(marker) = records.iter().find(|r| r.id == id && retain(r, now)) else {
        return Err(missing);
    };
    if !authentic(marker, origin, credential) {
        return Err(missing);
    }
    let binding = installation_binding(c, credential, &marker.intent).await?;
    let override_requested = forced(&marker.intent)?;
    if marker.installation_binding.as_ref() != Some(&binding)
        || !authorized(c, origin, credential, override_requested).await
    {
        return Err(missing);
    }
    let Some(Evidence::Consumed(phase)) = marker.provider_evidence else {
        return Err(missing);
    };
    let next = match phase {
        Phase::Accepted => "checkStatusOrReconcile",
        Phase::Refused => "reviewRefusal",
    };
    Ok(
        json!({"confirmation_id":id,"status":phase,"retryAllowed":false,"nextStep":next,
        "human_approval_verified":false,"dispatchEvidence":"unconfirmed"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn expired_release_cannot_enter_dispatch_and_marker_cannot_be_reused() {
        let path = std::env::temp_dir().join(format!("grab-expiry-{}", OsRng.next_u64()));
        std::fs::create_dir(&path).unwrap();
        let c = crate::router_tests::test_state(&path);
        let mut settings = super::super::tests::settings();
        let scopes = &mut settings.keys[0].scopes;
        scopes.push("libraries".into());
        scopes.push("execute_arr_grab".into());
        *c.gateway.settings.write().await = settings;
        let origin = GrantedOrigin("assistant".into());
        let credential = GrantedCredential::for_test("test-only");
        let intent: Operation = serde_json::from_value(json!({
            "operation":"release_grab","accept_profile_score":false,
            "selection":{"source":"radarr","movieId":7,"selectionRef":"a".repeat(64)}
        }))
        .unwrap();
        let now = crate::security::session::now();
        let mut record = Record {
            id: "c".repeat(32),
            origin: origin.0.clone(),
            intent: intent.clone(),
            provider_evidence: Some(Evidence::Release(json!({}))),
            installation_binding: Some(vec![1; 32]),
            created_at: now - LIFETIME,
            expires_at: now,
            mac: Vec::new(),
        };
        record.mac = credential
            .confirmation_mac(&record.signed_bytes().unwrap())
            .unwrap();
        let id = record.id.clone();
        file(&c.gateway).save(&vec![record]).await.unwrap();
        let send = json!({"action":"confirm","confirmation_id":id,"intent":intent,
            "assistant_attests_user_confirmation":true});
        let err = handle(&c, &origin, &credential, send).await.unwrap_err();
        let Json(body) = err.1;
        assert_eq!(body["arrFailure"], "confirmationExpired");
        let mut records = load(&c).await.unwrap();
        let mut record = records.pop().unwrap();
        sign(&mut record, &credential, Phase::Accepted).unwrap();
        assert!(authentic(&record, &origin, &credential));
        assert!(retain(&record, now));
        assert!(!retain(&record, record.created_at + RETENTION));
        record.provider_evidence = Some(Evidence::Release(json!({})));
        assert!(!record.matches(&origin, &credential, &intent, record.created_at));
        std::fs::remove_dir_all(path).unwrap();
    }
}
