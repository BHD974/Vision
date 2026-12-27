//! Explicit administrator-selected playback identities, never inferred from names.
use super::*;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PersonalIdentity {
    plex_account_id: Option<u64>,
    quven_viewer_id: Option<String>,
    jellyfin_user_id: Option<String>,
}

impl PersonalIdentity {
    /// Checks the explicit personal identity invariants.
    pub(crate) fn valid(&self) -> bool {
        self.jellyfin_user_id
            .as_ref()
            .is_none_or(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            && self.plex_account_id.is_none_or(|id| id > 0)
            && self.quven_viewer_id.as_ref().is_none_or(|id| {
                !id.is_empty()
                    && id.len() <= 256
                    && id.trim() == id
                    && !id.chars().any(char::is_control)
            })
    }

    pub(crate) fn jellyfin_user(&self) -> Option<&str> {
        self.jellyfin_user_id.as_deref()
    }

    pub(crate) fn configured(&self, plex: bool) -> bool {
        if plex {
            self.plex_account_id.is_some()
        } else {
            self.quven_viewer_id.is_some()
        }
    }

    /// Returns only the administrator-selected Plex account for local joins.
    pub(crate) fn plex_id(&self) -> Option<u64> {
        self.plex_account_id
    }

    pub(crate) fn matches_plex(&self, row: &Value) -> bool {
        self.plex_account_id
            .is_some_and(|id| row["accountId"].as_u64() == Some(id))
    }
}

fn file(c: &Shared) -> crate::storage::json_file::JsonFile<PersonalIdentity> {
    crate::storage::json_file::JsonFile::new(
        c.gateway.file.with_file_name("personal-identity.json"),
    )
}

pub(crate) async fn load(c: &Shared) -> Result<PersonalIdentity, ApiError> {
    let identity = file(c).load_or_default().await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Personal identity unavailable",
        )
    })?;
    if !identity.valid() {
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Invalid stored personal identity",
        ));
    }
    Ok(identity)
}

pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<PersonalIdentity>, ApiError> {
    Ok(Json(load(&c).await?))
}

/// Caller holds history_lock throughout invalidation and configuration replacement.
pub(crate) async fn invalidate_locked(c: &Shared, names: &[&str]) -> Result<(), ApiError> {
    c.gateway
        .history_revision
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let schedule = "personal-plex-watch-schedule.json";
    let extra = names
        .contains(&"personal-plex-watch-index.json")
        .then_some(schedule);
    for name in extra.into_iter().chain(names.iter().copied()) {
        match tokio::fs::remove_file(c.gateway.file.with_file_name(name)).await {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Personal index reset failed",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) async fn save(
    State(c): State<Shared>,
    Json(identity): Json<PersonalIdentity>,
) -> Result<Json<PersonalIdentity>, ApiError> {
    if !identity.valid() {
        return Err(error(StatusCode::BAD_REQUEST, "Invalid personal identity"));
    }
    let _guard = c.gateway.update_lock.lock().await;
    let _history_guard = c.gateway.history_lock.lock().await;
    if load(&c).await? != identity {
        invalidate_locked(
            &c,
            &[
                "personal-plex-index.json",
                "personal-quven-index.json",
                "personal-jellyfin-index.json",
                "personal-plex-metadata.json",
                "personal-plex-watch-index.json",
            ],
        )
        .await?;
    }
    file(&c).save(&identity).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Personal identity unavailable",
        )
    })?;
    Ok(Json(identity))
}

pub(crate) async fn profiles(State(c): State<Shared>) -> Json<Value> {
    let (plex, jellyfin) = tokio::join!(
        crate::plex::personal_accounts(&c),
        crate::jellyfin::personal_accounts(&c)
    );
    let unavailable = || json!({"items":[],"availability":"unavailable","partial":true});
    Json(json!({
        "plex":plex.unwrap_or_else(|_| unavailable()),
        "quven":{"items":[],"availability":"mcpProfileScoped","partial":false},
        "jellyfin":jellyfin.unwrap_or_else(|_| unavailable())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_identity_only_and_missing_identity_fails_closed() {
        let identity = PersonalIdentity {
            plex_account_id: Some(42),
            quven_viewer_id: Some("profile-a".into()),
            jellyfin_user_id: None,
        };
        assert!(identity.matches_plex(&json!({"accountId":42})));
        assert!(!identity.matches_plex(&json!({"accountId":43})));
        assert!(!identity.matches_plex(&json!({"user":"profile-a"})));
        assert!(!PersonalIdentity::default().matches_plex(&json!({})));
    }
}

#[cfg(test)]
#[tokio::test]
async fn connection_invalidation_removes_only_affected_cache_and_advances_revision() {
    let dir = std::env::temp_dir().join(format!("personal-reset-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let plex = c.gateway.file.with_file_name("personal-plex-index.json");
    let metadata = c.gateway.file.with_file_name("personal-plex-metadata.json");
    let quven = c.gateway.file.with_file_name("personal-quven-index.json");
    for path in [&plex, &metadata, &quven] {
        tokio::fs::write(path, b"{}").await.unwrap();
    }
    let before = c
        .gateway
        .history_revision
        .load(std::sync::atomic::Ordering::SeqCst);
    let _guard = c.gateway.history_lock.lock().await;
    invalidate_locked(
        &c,
        &["personal-plex-index.json", "personal-plex-metadata.json"],
    )
    .await
    .unwrap();
    assert!(!plex.exists());
    assert!(!metadata.exists());
    assert!(quven.exists());
    assert_eq!(
        c.gateway
            .history_revision
            .load(std::sync::atomic::Ordering::SeqCst),
        before + 1
    );
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
