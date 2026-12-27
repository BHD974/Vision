//! Bound inspection for historical receipts. No dispatch capability.
use super::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;

const WAIT: std::time::Duration = std::time::Duration::from_secs(12);

/// A prepared request retains the same client, configuration and policy snapshot.
pub(crate) struct Prepared {
    delegated: Option<Action>,
    settings: Settings,
    policy: restart_policy::Policy,
    pub(crate) binding: String,
    pub(crate) view: Value,
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Conteneur Portainer non éligible")
}

fn binding(c: &Shared, settings: &Settings, policy: &restart_policy::Policy) -> Option<String> {
    let key = crate::security::crypto::derive_subkey(
        c.access_token.as_deref()?,
        b"portainer-approval-binding",
    )?;
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&key).ok()?;
    mac.update(json!([settings, policy]).to_string().as_bytes());
    Some(crate::security::crypto::lower_hex(
        &mac.finalize().into_bytes(),
    ))
}

impl Prepared {
    /// Compares the stored settings and opt-in policy without network access.
    pub(crate) async fn still_current(&self, c: &Shared) -> bool {
        let Ok(Some(current)) = SETTINGS.load::<Settings>(c).await else {
            return false;
        };
        current.url == self.settings.url
            && current.api_key == self.settings.api_key
            && restart_policy::load_for(c, &current, self.delegated.is_some())
                .await
                .as_ref()
                == Some(&self.policy)
    }
}

/// Performs a bounded, fresh, deny-by-default inspection of an exact target.
pub(crate) async fn prepare(c: &Shared, environment: u64, id: &str) -> Result<Prepared, ApiError> {
    prepare_for(c, environment, id, None).await
}

/// Checks fresh list and inspect evidence. Review mode cannot dispatch.
pub(crate) async fn prepare_for(
    c: &Shared,
    environment: u64,
    id: &str,
    delegated: Option<Action>,
) -> Result<Prepared, ApiError> {
    let settings = SETTINGS.load::<Settings>(c).await?.ok_or_else(conflict)?;
    let policy = restart_policy::load_for(c, &settings, delegated.is_some())
        .await
        .ok_or_else(conflict)?;
    let binding = binding(c, &settings, &policy).ok_or_else(conflict)?;
    let args = operational::parse(json!({"environment":environment,"containerId":id}))
        .ok_or_else(conflict)?;
    let view = tokio::time::timeout(WAIT, async {
        let client = Client::connect(c, &settings).await?;
        let view = operational::observe(&client, args, Some(&policy))
            .await
            .ok_or_else(conflict)?;
        Ok::<_, ApiError>(view)
    })
    .await
    .map_err(|_| conflict())??;
    let prepared = Prepared {
        delegated,
        settings,
        policy,
        binding,
        view,
    };
    if prepared.view["availability"] != "confirmed"
        || prepared.view["environment"] != environment
        || prepared.view["container"]["id"] != id
        || prepared.view["restartPreflight"]["reviewEligible"] != true
        || prepared.view["stateConflict"] != false
        || prepared.view["paused"] != false
        || prepared.view["restarting"] != false
        || !prepared.still_current(c).await
    {
        return Err(conflict());
    }
    Ok(prepared)
}
