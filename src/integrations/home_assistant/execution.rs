//! Single-use, session-bound, explicitly confirmed lighting dispatch.
use super::*;
use std::time::Instant;

const LIFETIME: Duration = Duration::from_secs(60);

pub(super) struct Ticket {
    id: String,
    session: String,
    issued: Instant,
    revision: String,
    entity_id: String,
    action: commands::Action,
    state: String,
}

fn session_binding(c: &Shared, headers: &HeaderMap) -> Result<String, ApiError> {
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    let cookie = crate::security::session::unique_session_cookie(headers)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Session requise"))?;
    crate::security::session::sign(token, &format!("home-assistant-command:{cookie}"))
        .ok_or_else(unavailable)
}

fn conflict() -> ApiError {
    error(
        StatusCode::CONFLICT,
        "Confirmation Home Assistant expirée ou modifiée",
    )
}

fn enabled(stored: &Stored) -> Result<(), ApiError> {
    if !stored.execution_enabled {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Commandes Home Assistant désactivées",
        ));
    }
    Ok(())
}

/// Creates a volatile, single-use ticket after reading the exact allowed target.
pub(crate) async fn prepare(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<commands::Request>,
) -> Result<Json<Value>, ApiError> {
    let home = &c.gateway.home_assistant;
    let _permit = home.slot.try_acquire().map_err(|_| conflict())?;
    require_session(&c, &headers).await?;
    let session = session_binding(&c, &headers)?;
    let connection = {
        let current = home.stored.read().await;
        enabled(&current)?;
        if current.revision != input.revision {
            return Err(conflict());
        }
        input.authorize(&current.allowed_lights)?;
        current.connection.clone().ok_or_else(unavailable)?
    };
    *home.ticket.lock().await = None;
    let body = read(&connection.request(), c.network_policy, Read::Entities).await?;
    require_session(&c, &headers).await?;
    let state = commands::current_state(&body, &input.entity_id)?;
    if state == input.action.desired() {
        return Ok(Json(
            json!({"alreadySatisfied":true,"dispatched":false,"private":true}),
        ));
    }
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let id = crypto::lower_hex(&random);
    let result = json!({
        "ticket":id,"entityId":input.entity_id,"revision":input.revision,
        "currentState":state,"desiredState":input.action.desired(),
        "expiresInSeconds":60,"confirmationRequired":true,
        "alreadySatisfied":false,"dispatched":false,"private":true
    });
    *home.ticket.lock().await = Some(Ticket {
        id,
        session,
        issued: Instant::now(),
        revision: input.revision,
        entity_id: input.entity_id,
        action: input.action,
        state: state.into(),
    });
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm {
    confirm: bool,
    ticket: String,
}

/// Consumes the matching ticket before any network I/O; no retry or fallback.
pub(crate) async fn execute(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Confirm>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || input.ticket.len() != 32 {
        return Err(error(StatusCode::BAD_REQUEST, "Confirmation requise"));
    }
    let home = &c.gateway.home_assistant;
    let _permit = home.slot.try_acquire().map_err(|_| conflict())?;
    require_session(&c, &headers).await?;
    let session = session_binding(&c, &headers)?;
    let ticket = {
        let mut pending = home.ticket.lock().await;
        let matches = pending.as_ref().is_some_and(|ticket| {
            ticket.id == input.ticket
                && ticket.session == session
                && ticket.issued.elapsed() < LIFETIME
        });
        if !matches {
            return Err(conflict());
        }
        pending.take().ok_or_else(conflict)?
    };
    let connection = {
        let current = home.stored.read().await;
        enabled(&current)?;
        if current.revision != ticket.revision
            || !current.allowed_lights.contains(&ticket.entity_id)
        {
            return Err(conflict());
        }
        current.connection.clone().ok_or_else(unavailable)?
    };
    let client =
        crate::security::network::safe_command_client(&connection.url, c.network_policy).await?;
    let body = read_with_client(&connection.request(), &client, Read::Entities).await?;
    let state = commands::current_state(&body, &ticket.entity_id)?;
    if state != ticket.state || ticket.issued.elapsed() >= LIFETIME {
        return Err(conflict());
    }
    require_session(&c, &headers).await?;
    if ticket.issued.elapsed() >= LIFETIME {
        return Err(conflict());
    }
    let response = client
        .post(format!(
            "{}/api/services/light/{}",
            connection.url.trim_end_matches('/'),
            ticket.action.service()
        ))
        .bearer_auth(&connection.token)
        .json(&json!({"entity_id":ticket.entity_id}))
        .send()
        .await;
    // Even an HTTP error can follow a side effect. Never retry or claim a physical state.
    let accepted = response.is_ok_and(|response| response.status() == StatusCode::OK);
    require_session(&c, &headers).await?;
    Ok(Json(json!({
        "dispatchAttempted":true,"outcome":if accepted {"accepted"} else {"uncertain"},
        "physicalStateVerified":false,"retryAllowed":false,"private":true
    })))
}

#[cfg(test)]
#[path = "execution_tests.rs"]
mod tests;
