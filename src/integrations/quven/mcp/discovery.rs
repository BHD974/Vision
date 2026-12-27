use super::*;

pub(super) fn project_tools(payload: &Value) -> Result<Value, ApiError> {
    let tools = payload
        .get("tools")
        .and_then(Value::as_array)
        .filter(|tools| tools.len() <= MAX_TOOLS)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Catalogue MCP Quven invalide"))?;
    if payload.get("nextCursor").is_some() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Catalogue MCP Quven incomplet",
        ));
    }
    let mut discovered = Vec::new();
    let mut blocked = 0usize;
    let mut schemas = serde_json::Map::new();
    for item in tools {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            return Err(error(StatusCode::BAD_GATEWAY, "Outil MCP Quven invalide"));
        };
        if READ_TOOLS.contains(&name) {
            if !discovered.contains(&name) {
                discovered.push(name);
                if let Some(schema) = item.get("inputSchema").filter(|v| v.is_object()) {
                    schemas.insert(name.to_owned(), schema.clone());
                }
            }
        } else {
            blocked += 1;
        }
    }
    Ok(json!({
        "connected": true,
        "readOnly": true,
        "tools": discovered,
        "blockedTools": blocked,
        "inputSchemas": schemas,
        "executionAllowed": false,
        "discoveryOnly": true
    }))
}
