//! REST access to the same scoped tool registry and dispatcher as MCP.
use super::*;

async fn check(c: &Shared, headers: &axum::http::HeaderMap) -> Result<(), ApiError> {
    if !c.gateway.settings.read().await.mcp_enabled {
        return Err(error(StatusCode::NOT_FOUND, "Assistant tools disabled"));
    }
    if headers.contains_key(axum::http::header::ORIGIN)
        || headers.contains_key(axum::http::header::REFERER)
    {
        return Err(error(StatusCode::FORBIDDEN, "Assistant origin forbidden"));
    }
    Ok(())
}

pub(in crate::gateway) async fn list(
    State(c): State<Shared>,
    Extension(scopes): Extension<GrantedScopes>,
    Extension(origin): Extension<GrantedOrigin>,
    Extension(credential): Extension<GrantedCredential>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Value>, ApiError> {
    check(&c, &headers).await?;
    let Json(response) = dispatch::dispatch(
        c,
        scopes,
        origin,
        credential,
        json!({"method":"tools/list"}),
        json!(1),
    )
    .await?;
    Ok(Json(response["result"].clone()))
}

pub(in crate::gateway) async fn call(
    State(c): State<Shared>,
    Extension(scopes): Extension<GrantedScopes>,
    Extension(origin): Extension<GrantedOrigin>,
    Extension(credential): Extension<GrantedCredential>,
    headers: axum::http::HeaderMap,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    check(&c, &headers).await?;
    let name = validate_input(&input)?;
    if !tool_allowed(&scopes, name) {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Tool unavailable or forbidden",
        ));
    }
    let Json(response) = dispatch::dispatch(
        c,
        scopes,
        origin,
        credential,
        json!({"method":"tools/call","params":input}),
        json!(1),
    )
    .await?;
    if response.get("error").is_some() {
        return Err(error(StatusCode::BAD_REQUEST, "Invalid tool arguments"));
    }
    Ok(Json(response["result"].clone()))
}

fn validate_input(input: &Value) -> Result<&str, ApiError> {
    call_name(input, false).ok_or_else(|| error(StatusCode::BAD_REQUEST, "Invalid tool request"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_rejects_malformed_tool_envelopes() {
        for input in [
            json!(null),
            json!([]),
            json!({"name":""}),
            json!({"name":"vision_status","arguments":null}),
            json!({"name":"vision_status","arguments":[]}),
            json!({"name":"vision_status","method":"execute"}),
        ] {
            assert!(validate_input(&input).is_err());
        }
        assert_eq!(
            validate_input(&json!({"name":"vision_status","arguments":{}})).ok(),
            Some("vision_status")
        );
    }
}
