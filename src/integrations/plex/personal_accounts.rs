use super::client::Reader;
use super::*;
use std::sync::atomic::Ordering;

// PMS system account 1 is the server owner; a selected ID alone proves nothing.
pub(super) const OWNER_ACCOUNT: u64 = 1;

fn account_id(row: &Value) -> Option<u64> {
    row["id"]
        .as_u64()
        .or_else(|| row["id"].as_str()?.parse().ok())
}

pub(super) fn unique_owner(rows: &[Value]) -> bool {
    rows.len() <= 500
        && rows
            .iter()
            .filter(|row| account_id(row) == Some(OWNER_ACCOUNT))
            .count()
            == 1
}

pub(crate) async fn personal_accounts(c: &Shared) -> Result<Value, ApiError> {
    let revision = c.gateway.history_revision.load(Ordering::SeqCst);
    let settings = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex not configured"))?;
    let reader = Reader::new(&settings, c.network_policy)
        .await
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Plex accounts unavailable"))?;
    let raw = reader.page("/accounts").await?;
    let rows = raw
        .pointer("/MediaContainer/Account")
        .and_then(Value::as_array)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Plex accounts unavailable"))?;
    let items: Vec<_> = rows
        .iter()
        .take(500)
        .filter_map(|row| {
            let id = account_id(row).filter(|id| *id > 0)?;
            Some(json!({"id":id,"name":super::history_art::account_name(&raw,id)?}))
        })
        .collect();
    let selected = crate::gateway::personal_identity::load(c)
        .await
        .ok()
        .and_then(|identity| identity.plex_id());
    let owner_verified = selected == Some(OWNER_ACCOUNT)
        && unique_owner(rows)
        && reader.owner_token_verified().await
        && c.gateway.history_revision.load(Ordering::SeqCst) == revision;
    Ok(json!({
        "items":items,"partial":rows.len()>500,
        "watchStatusIdentity":{
            "ownerTokenVerified":owner_verified,
            "selectedAccountVerified":owner_verified,
            "reason":if owner_verified {"ownerTokenAndSelectedAccount"}
                else {"selectedAccountNotVerified"},
            "watchStatusAvailable":owner_verified
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};

    #[test]
    fn owner_mapping_requires_one_explicit_system_account() {
        assert!(unique_owner(&[json!({"id":"1"}), json!({"id":2})]));
        assert!(!unique_owner(&[json!({"id":1}), json!({"id":"1"})]));
        assert!(!unique_owner(&[json!({"id":2,"name":"Owner"})]));
        assert!(!unique_owner(&vec![json!({"id":1}); 501]));
    }

    #[tokio::test]
    async fn owner_proof_rejects_authentication_bypass_and_other_tokens() {
        for (bypass, token, claimed, expected) in [
            (false, "owner-fixture", true, true),
            (false, "other-fixture", true, false),
            (true, "owner-fixture", true, false),
            (false, "owner-fixture", false, false),
        ] {
            let router = Router::new()
                .route(
                    "/identity",
                    get(move || async move {
                        Json(json!({"MediaContainer":{
                            "claimed":claimed,"machineIdentifier":"fixture-server"
                        }}))
                    }),
                )
                .route(
                    "/myplex/account",
                    get(move |headers: axum::http::HeaderMap| async move {
                        if bypass
                            || headers
                                .get("x-plex-token")
                                .is_some_and(|value| value == "owner-fixture")
                        {
                            Ok(Json(json!({"MyPlex":{
                                "signInState":"ok","username":"fixture"
                            }})))
                        } else {
                            Err(StatusCode::FORBIDDEN)
                        }
                    }),
                );
            let (url, task) = crate::router_tests::test_server(router).await;
            let settings = RadarrSettings {
                url,
                api_key: token.into(),
            };
            let reader = Reader::new(&settings, NetworkPolicy::LoopbackTest)
                .await
                .unwrap();
            assert_eq!(reader.owner_token_verified().await, expected);
            task.abort();
        }
    }
}
