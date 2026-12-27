//! Shared confirmation and durable tracking of an exact ARR release.
#[path = "approval_grab.rs"]
pub(crate) mod delegated;
use super::*;
use crate::manual_grab::{self, Choice};
use crate::models::{GrabRelease, RadarrSettings};
use release_review::Selection;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attempt {
    fingerprint: String,
    submitted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) transfer_ref: Option<String>,
    pub(super) queue_observed: Option<bool>,
}

/// Returns a validated journal identity without claiming upstream success.
pub(super) fn validated_fingerprint(item: &Proposal) -> Option<&str> {
    let attempt = item.release_attempt.as_ref()?;
    let hash = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    if item.input.release.is_none()
        || item.input.target.is_some()
        || !hash(&attempt.fingerprint)
        || attempt
            .transfer_ref
            .as_deref()
            .is_some_and(|value| !hash(value))
        || !attempt.submitted
            && (attempt.transfer_ref.is_some() || attempt.queue_observed.is_some())
        || attempt.queue_observed == Some(true) && attempt.transfer_ref.is_none()
    {
        return None;
    }
    Some(&attempt.fingerprint)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Confirmation {
    confirm: bool,
    selection_ref: String,
}

pub(crate) struct Reviewed {
    id: String,
    origin: String,
    selection: Selection,
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Sélection ARR non disponible")
}

pub(super) fn submitted(item: &Proposal) -> bool {
    item.release_attempt.as_ref().is_some_and(|a| a.submitted)
}

pub(super) fn eligible(item: &Proposal, now: u64) -> bool {
    item.status == ProposalStatus::Approved
        && item.input.kind == ProposalKind::QualityReview
        && item.input.release.is_some()
        && item.input.target.is_none()
        && item.release_attempt.is_none()
        && item.execution_attempted_at.is_none()
        && item.execution_request_id.is_none()
        && item
            .decided_at
            .is_some_and(|t| t >= item.created_at && t <= now)
        && now < item.expires_at
}

impl Reviewed {
    fn target(&self) -> (&str, u64, u64, &str) {
        match &self.selection {
            Selection::Radarr {
                movie_id,
                reference,
            } => ("radarr", *movie_id, 0, reference),
            Selection::Sonarr {
                series_id,
                episode_id,
                reference,
            } => ("sonarr", *series_id, *episode_id, reference),
        }
    }

    fn scope(&self, settings: &RadarrSettings) -> String {
        let (source, parent, item, _) = self.target();
        release_review::scope(&self.origin, source, parent, item, settings)
    }

    /// Resolves only one matching raw row from an uncached provider search.
    pub(crate) fn resolve(
        &self,
        settings: &RadarrSettings,
        releases: &Value,
    ) -> Result<GrabRelease, ApiError> {
        let scope = self.scope(settings);
        let reference = self.target().3;
        let rows = releases.as_array().ok_or_else(conflict)?;
        let mut matches = rows.iter().filter(|row| {
            let quality = &row["quality"]["quality"]["name"];
            mcp::fingerprint(&scope, row, quality).as_deref() == Some(reference)
        });
        let row = matches.next().ok_or_else(conflict)?;
        if matches.next().is_some()
            || row["rejected"] != false
            || !row["rejections"].as_array().is_some_and(Vec::is_empty)
        {
            return Err(conflict());
        }
        Ok(GrabRelease {
            confirm: true,
            guid: row["guid"].as_str().ok_or_else(conflict)?.to_owned(),
            indexer_id: row["indexerId"].as_i64().ok_or_else(conflict)?,
            selection: None,
        })
    }

    /// Rechecks the active key and configuration under the approval lock.
    pub(crate) async fn reserve(
        self,
        c: &Shared,
        provider: &RadarrSettings,
        row: &Value,
    ) -> Result<(), ApiError> {
        let _guard = c.gateway.approval_lock.lock().await;
        let settings = c.gateway.settings.read().await;
        if !origin_can_execute(&settings, &self.origin)
            || !self.selection.allowed(&settings, &self.origin)
        {
            return Err(conflict());
        }
        let current = match self.selection {
            Selection::Radarr { .. } => c.settings.read().await,
            Selection::Sonarr { .. } => c.sonarr.read().await,
        };
        let active = current.as_ref().ok_or_else(conflict)?;
        if self.scope(active) != self.scope(provider) {
            return Err(conflict());
        }
        let mut records = load(c, crate::security::session::now()).await?;
        let identity = json!([provider.url, row["indexerId"], row["guid"]]);
        let fingerprint = digest_token(&identity.to_string());
        let created = records
            .iter()
            .find(|r| r.id == self.id)
            .ok_or_else(conflict)?
            .created_at;
        delegated::check_overlap(c, &records, &self.selection, created).await?;
        self.mark(&mut records, fingerprint, crate::security::session::now())?;
        file(c).save(&records).await.map_err(|_| storage_error())
    }

    fn mark(
        &self,
        records: &mut [Proposal],
        fingerprint: String,
        now: u64,
    ) -> Result<(), ApiError> {
        let mut attempts = records.iter().filter_map(|r| r.release_attempt.as_ref());
        if attempts.any(|a| a.fingerprint == fingerprint) {
            return Err(conflict());
        }
        let item = records
            .iter_mut()
            .find(|r| r.id == self.id && r.origin == self.origin)
            .filter(|r| eligible(r, now) && r.input.release.as_ref() == Some(&self.selection))
            .ok_or_else(conflict)?;
        item.execution_attempted_at = Some(now);
        item.release_attempt = Some(Attempt {
            fingerprint,
            submitted: false,
            queue_observed: None,
            transfer_ref: None,
        });
        Ok(())
    }
}

/// A human decision alone never dispatches a download.
pub(crate) async fn execute(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Confirmation>,
) -> Result<Json<Value>, ApiError> {
    let review = {
        let _guard = c.gateway.approval_lock.lock().await;
        let now = crate::security::session::now();
        let records = load(&c, now).await?;
        let item = records
            .iter()
            .find(|r| r.id == id && eligible(r, now))
            .ok_or_else(conflict)?;
        let selection = item.input.release.clone().ok_or_else(conflict)?;
        let settings = c.gateway.settings.read().await;
        if !origin_can_execute(&settings, &item.origin)
            || !selection.allowed(&settings, &item.origin)
        {
            return Err(conflict());
        }
        Reviewed {
            id: id.clone(),
            origin: item.origin.clone(),
            selection,
        }
    };
    let (_, parent, child, reference) = review.target();
    if !input.confirm || reference != input.selection_ref || parent == 0 {
        return Err(conflict());
    }
    let Json(result) = match review.selection {
        Selection::Radarr { .. } => {
            manual_grab::movie(c.clone(), parent, Choice::Approved(review)).await?
        }
        Selection::Sonarr { .. } if child > 0 => {
            manual_grab::episode(c.clone(), parent, child, Choice::Approved(review)).await?
        }
        Selection::Sonarr { .. } => return Err(conflict()),
    };
    save_submission(&c, &id, &result).await?;
    Ok(Json(result))
}

async fn save_submission(c: &Shared, id: &str, result: &Value) -> Result<(), ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let mut records = load(c, crate::security::session::now()).await?;
    let attempt = records
        .iter_mut()
        .find(|r| r.id == id)
        .and_then(|r| r.release_attempt.as_mut())
        .ok_or_else(storage_error)?;
    attempt.submitted = result["submitted"] == true;
    attempt.transfer_ref = result["transferRef"].as_str().map(str::to_owned);
    attempt.queue_observed = result["queueObserved"].as_bool();
    validate_attempt_records(&records)?;
    file(c).save(&records).await.map_err(|_| storage_error())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_grab_rejects_drift_and_duplicate_attempts() {
        let config = RadarrSettings {
            url: "https://example.invalid".into(),
            api_key: "example".into(),
        };
        let row = json!({"guid":"a","indexerId":8,"title":"Demo","rejected":false,
            "rejections":[],"quality":{"quality":{"name":"HD"}},"size":100});
        let scope = release_review::scope("app", "radarr", 7, 0, &config);
        let reference = mcp::fingerprint(&scope, &row, &json!("HD")).unwrap();
        let selection = Selection::Radarr {
            movie_id: 7,
            reference,
        };
        let review = Reviewed {
            id: "p".into(),
            origin: "app".into(),
            selection: selection.clone(),
        };
        assert!(review.resolve(&config, &json!([row])).is_ok());
        assert!(review.resolve(&config, &json!([row, row])).is_err());
        let mut changed = row.clone();
        changed["size"] = json!(101);
        assert!(review.resolve(&config, &json!([changed])).is_err());
        let mut rejected = row;
        rejected["rejected"] = json!(true);
        assert!(review.resolve(&config, &json!([rejected])).is_err());
        let data = json!({"id":"p","origin":"app","createdAt":10,"expiresAt":30,
            "status":"approved","decidedAt":12,"input":{"title":"Demo",
            "kind":"quality_review","release":selection,"justification":"Check",
            "consequences":"Review"}});
        let item: Proposal = serde_json::from_value(data).unwrap();
        let mut records = vec![item.clone()];
        assert!(review.mark(&mut records, "a".into(), 30).is_err());
        assert!(review.mark(&mut records, "a".into(), 14).is_ok());
        assert!(review.mark(&mut records, "a".into(), 15).is_err());
        assert!(!submitted(&records[0]));
        records[0].id = "previous".into();
        records.push(item);
        assert!(review.mark(&mut records, "a".into(), 16).is_err());
    }

    #[test]
    fn inconsistent_release_evidence_and_duplicate_fingerprints_are_rejected() {
        let data = json!({"id":"p","origin":"app","createdAt":10,"expiresAt":30,
            "status":"approved","decidedAt":12,"executionAttemptedAt":14,
            "input":{"title":"Demo","kind":"quality_review","justification":"Check",
            "consequences":"Review","release":{"source":"radarr","movieId":7,
            "selectionRef":"a".repeat(64)}},"releaseAttempt":{"fingerprint":"b".repeat(64),
            "submitted":false,"queueObserved":null}});
        let item: Proposal = serde_json::from_value(data).unwrap();
        assert!(validate_attempt_records(std::slice::from_ref(&item)).is_ok());
        let mut duplicate = item.clone();
        duplicate.id = "other".into();
        assert!(validate_attempt_records(&[item.clone(), duplicate]).is_err());
        let mut invalid = item.clone();
        invalid.release_attempt.as_mut().unwrap().queue_observed = Some(true);
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_err());
        invalid.release_attempt.as_mut().unwrap().submitted = true;
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_err());
        invalid.release_attempt.as_mut().unwrap().transfer_ref = Some("c".repeat(64));
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_ok());
        invalid.input.release = None;
        assert!(validate_attempt_records(&[invalid]).is_err());
    }

    #[tokio::test]
    async fn concurrent_confirmations_send_one_fresh_row_and_record_queue_evidence() {
        use axum::{routing::get, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let row = json!({"guid":"synthetic","indexerId":8,"title":"Demo","rejected":false,
            "rejections":[],"quality":{"quality":{"name":"HD"}},"size":100,"movieId":7});
        let fixture = row.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let releases = get(move || async move { Json(json!([fixture])) });
        let app = Router::new()
            .route("/api/v3/movie/7", get(|| async { Json(json!({"id":7})) }))
            .route(
                "/api/v3/release",
                releases.post(move |Json(body): Json<Value>| async move {
                    assert_eq!(body["guid"], "synthetic");
                    assert_eq!(body["movieId"], 7);
                    counter.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"downloadId":"receipt"}))
                }),
            )
            .route(
                "/api/v3/queue",
                get(|| async {
                    let records = json!([{"movieId":7,"downloadId":"receipt"}]);
                    Json(json!({"records":records}))
                }),
            );
        let (url, server) = crate::router_tests::test_server(app).await;
        let dir = std::env::temp_dir().join(format!("grab-{}", OsRng.next_u64()));
        std::fs::create_dir(&dir).unwrap();
        let c = crate::router_tests::test_state(&dir);
        let config = RadarrSettings {
            url,
            api_key: "example".into(),
        };
        let scope = release_review::scope("key-1", "radarr", 7, 0, &config);
        let reference = mcp::fingerprint(&scope, &row, &json!("HD")).unwrap();
        *c.settings.write().await = Some(config);
        let scopes = vec!["propose", "libraries"];
        *c.gateway.settings.write().await = origin_tests::settings(true, false, scopes);
        let data = json!({"title":"Other","kind":"quality_review","justification":"Check",
            "consequences":"Review","release":{"source":"radarr","movieId":7,
            "selectionRef":reference}});
        let origin = Extension(GrantedOrigin("key-1".into()));
        let input = Json(serde_json::from_value(data).unwrap());
        let Json(saved) = propose(State(c.clone()), origin, input).await.unwrap();
        assert_eq!(saved["proposal"]["input"]["title"], "Radarr #7 — Demo");
        let id = saved["proposal"]["id"].as_str().unwrap().to_owned();
        let decision = Decision {
            status: ProposalStatus::Approved,
        };
        let _ = decide(State(c.clone()), Path(id.clone()), Json(decision))
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let send = || {
            let confirmation = Confirmation {
                confirm: true,
                selection_ref: reference.clone(),
            };
            execute(State(c.clone()), Path(id.clone()), Json(confirmation))
        };
        let (first, second) = tokio::join!(send(), send());
        assert_ne!(first.is_ok(), second.is_ok());
        let Json(result) = first.or(second).unwrap();
        assert_eq!(result["queueObserved"], true);
        let state = status_for_origin(&c, "key-1", &id).await.unwrap();
        assert_eq!(state["execution"]["state"], "submitted");
        assert!(result["transferRef"].is_string());
        assert_eq!(state["execution"]["transferRef"], result["transferRef"]);
        assert!(send().await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
