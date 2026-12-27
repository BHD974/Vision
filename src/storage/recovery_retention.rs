//! Administrator-only advisory retention; no repository or journal writes.
use super::{authorized, conflict, invalid, journal, unavailable, Shared};
use crate::{
    storage::recovery_transport::{ready, retention as transport, Destination},
    ApiError,
};
use axum::{extract::State, http::HeaderMap, Json};
use serde::Deserialize;
use serde_json::{json, Value};

/// Closed retention preview request, bound to the operator-selected repository.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Request {
    destination: Destination,
    expected_repository_id: String,
    policy: transport::Policy,
}

/// Reads advisory retention metadata after registered administrator authorization.
pub(crate) async fn preview(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    if !journal::valid_id(&input.expected_repository_id, 64) || !input.policy.valid() {
        return Err(invalid());
    }
    let state = &c.gateway.recovery;
    if !state.enabled() || !ready(input.destination) || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let _permit = state
        .slot
        .clone()
        .try_acquire_owned()
        .map_err(|_| conflict())?;
    let report = transport::preview(
        input.destination,
        &input.expected_repository_id,
        input.policy,
    )
    .await
    .map_err(|_| unavailable())?;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    Ok(Json(json!({
        "destination":input.destination,
        "advisoryOnly":true,
        "deletionAllowed":false,
        "preview":report
    })))
}
