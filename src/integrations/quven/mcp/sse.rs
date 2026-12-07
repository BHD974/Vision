use serde_json::Value;

pub(super) fn has_sse_message(data: &[u8], id: i64) -> bool {
    std::str::from_utf8(data).ok().is_some_and(|text| {
        text.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
            .any(|message| message.get("id").and_then(Value::as_i64) == Some(id))
    })
}

use super::{error, ApiError, HeaderValue, StatusCode};

pub(super) fn sensitive_session(session: &str) -> Result<HeaderValue, ApiError> {
    let mut value = HeaderValue::from_str(session)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Session MCP Quven invalide"))?;
    value.set_sensitive(true);
    Ok(value)
}
