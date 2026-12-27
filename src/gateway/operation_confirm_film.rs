//! Consumes a credential-bound confirmation before any external write.
use super::*;

#[path = "operation_other_dispatch.rs"]
mod other;

pub(in crate::gateway) async fn installation_binding(
    c: &Shared,
    credential: &GrantedCredential,
    intent: &Operation,
) -> Result<Vec<u8>, ApiError> {
    let (store, service) = match intent {
        Operation::ContainerControl { .. } => return Err(approvals::portainer_review::retired()),
        Operation::ReleaseGrab { selection, .. } => {
            use crate::gateway::release_review::Selection;
            match selection {
                Selection::Radarr { .. } => (&c.settings, "radarr-grab-v1"),
                Selection::Sonarr { .. } => (&c.sonarr, "sonarr-grab-v1"),
            }
        }
        Operation::FilmAdd { .. } => (&c.settings, "radarr-installation-v1"),
        Operation::SeriesAdd { .. } => (&c.sonarr, "sonarr-installation-v1"),
        Operation::ArtistAdd { .. } => (&c.lidarr, "lidarr-installation-v1"),
        Operation::MovieRequest { .. } | Operation::SeriesRequest { .. } => {
            (&c.seerr, "seerr-installation-v1")
        }
        _ => return Err(denied()),
    };
    let settings = store.read().await;
    let settings = settings
        .as_ref()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    binding_for(credential, service, settings)
}

fn binding_for(
    credential: &GrantedCredential,
    service: &str,
    settings: &crate::models::RadarrSettings,
) -> Result<Vec<u8>, ApiError> {
    let bytes = serde_json::to_vec(&(service, &settings.url, &settings.api_key))
        .map_err(|_| unavailable())?;
    credential.confirmation_mac(&bytes).ok_or_else(unavailable)
}

async fn take(
    gateway: &GatewayState,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    id: &str,
    intent: &Operation,
) -> Result<Record, ApiError> {
    if !intent.valid() {
        return Err(denied());
    }
    let scope = intent.delegation_scope().ok_or_else(denied)?;
    let _guard = gateway.confirmation_lock.lock().await;
    let settings = gateway.settings.read().await;
    if !settings.mcp_enabled
        || !credential.still_authorized(&settings, origin, "mcp")
        || !credential.still_authorized(&settings, origin, scope)
    {
        return Err(denied());
    }
    let file = grab::file(gateway);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    validate_records(&records)?;
    let now = crate::security::session::now();
    if matches!(intent, Operation::ReleaseGrab { .. })
        && records.iter().any(|record| {
            record.id == id
                && now >= record.expires_at
                && record.matches(origin, credential, intent, record.created_at)
        })
    {
        return Err(crate::gateway::arr_failure::ArrFailure::ConfirmationExpired.response());
    }
    let index = records
        .iter()
        .position(|record| record.id == id && record.matches(origin, credential, intent, now))
        .ok_or_else(invalid_confirmation)?;
    if grab::consumed(&records[index]) {
        return Err(invalid_confirmation());
    }
    let record = records.remove(index);
    if record.provider_evidence.is_none() || record.installation_binding.is_none() {
        return Err(invalid_confirmation());
    }
    grab::accept(&mut records, &record, origin, credential, &settings, now)?;
    file.save(&records).await.map_err(|_| unavailable())?;
    drop(settings);
    Ok(record)
}

pub(super) async fn confirm(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    id: String,
    intent: Operation,
) -> Result<Value, ApiError> {
    let record = take(&c.gateway, origin, credential, &id, &intent).await?;
    match record.provider_evidence.clone() {
        Some(Evidence::Container(_)) => Err(approvals::portainer_review::retired()),
        Some(Evidence::Release(view)) => {
            let proof = consent(record, view)?;
            grab::dispatch(c, origin, credential, proof).await
        }
        Some(Evidence::Arr(evidence)) => {
            let proof = approvals::FilmConfirmation {
                id: record.id,
                intent: record.intent,
                evidence,
                installation_binding: record
                    .installation_binding
                    .ok_or_else(invalid_confirmation)?,
                expires_at: record.expires_at,
            };
            approvals::execute_delegated_film(c, origin, credential, proof).await
        }
        Some(evidence) => other::dispatch(c, origin, credential, record, evidence).await,
        None => Err(invalid_confirmation()),
    }
}

fn consent(record: Record, view: Value) -> Result<Consent, ApiError> {
    Ok(Consent {
        id: record.id,
        intent: record.intent,
        created: record.created_at,
        expires: record.expires_at,
        binding: record
            .installation_binding
            .ok_or_else(invalid_confirmation)?,
        view,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_confirmations_consume_only_once() {
        let dir = std::env::temp_dir().join(format!("vision-film-{:016x}", OsRng.next_u64()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let gateway = GatewayState::new(dir.join("gateway.json"), super::super::tests::settings());
        let origin = GrantedOrigin("assistant".into());
        let credential = GrantedCredential::for_test("test-only");
        let intent = super::super::tests::intent();
        let prepared = change_with_evidence(
            &gateway,
            &origin,
            &credential,
            Request::Prepare {
                intent: intent.clone(),
            },
            Some(Evidence::Arr(approvals::ArrEvidence {
                title: "Demo".into(),
                root_folder: "/movies".into(),
                quality_profile: "HD".into(),
            })),
            Some(vec![1; 32]),
        )
        .await
        .unwrap();
        let id = prepared["confirmation_id"].as_str().unwrap();
        let (a, b) = tokio::join!(
            take(&gateway, &origin, &credential, id, &intent),
            take(&gateway, &origin, &credential, id, &intent)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let restored = GatewayState::new(dir.join("gateway.json"), super::super::tests::settings());
        assert!(take(&restored, &origin, &credential, id, &intent)
            .await
            .is_err());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
