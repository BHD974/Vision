use super::*;

pub(super) async fn probe(state: &Shared, settings: &McpSettings) -> Result<Value, ApiError> {
    run(state, settings, false).await
}

pub(super) async fn run(
    state: &Shared,
    settings: &McpSettings,
    history: bool,
) -> Result<Value, ApiError> {
    settings.validate()?;
    let client = safe_client_with_policy(&settings.origin()?, state.network_policy).await?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {}", settings.api_key))
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Clé MCP Quven invalide"))?;
    bearer.set_sensitive(true);
    let (initialized, session) = exchange(
        &client,
        &settings.url,
        &bearer,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "Vision", "version": env!("CARGO_PKG_VERSION")}
            }
        }),
    )
    .await?;
    let version = initialized
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "2025-03-26" | "2025-06-18" | "2025-11-25"))
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Version MCP Quven incompatible"))?;
    if !initialized
        .get("capabilities")
        .is_some_and(Value::is_object)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Initialisation MCP Quven invalide",
        ));
    }
    exchange(
        &client,
        &settings.url,
        &bearer,
        session.as_deref(),
        Some(version),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await?;
    let (listed, _) = exchange(
        &client,
        &settings.url,
        &bearer,
        session.as_deref(),
        Some(version),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    )
    .await?;
    let discovered = project_tools(&listed)?;
    if !history {
        return Ok(discovered);
    }
    let schema = &discovered["inputSchemas"]["recently_watched"];
    if !settings.enabled
        || schema["type"] != "object"
        || schema
            .get("required")
            .is_some_and(|required| !required.as_array().is_some_and(Vec::is_empty))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Schéma de lecture personnelle Quven incompatible",
        ));
    }
    let (result, _) = exchange(
        &client,
        &settings.url,
        &bearer,
        session.as_deref(),
        Some(version),
        json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"recently_watched","arguments":{"limit":50}}
        }),
    )
    .await?;
    if result["isError"] == true {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Lecture personnelle Quven refusée",
        ));
    }
    super::personal::project(&result)
}
