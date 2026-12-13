//! Read-only Portainer inventory for scoped MCP clients.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    environment: Option<u64>,
}

pub(super) async fn inspect(c: &Shared, args: Value) -> Result<Value, ()> {
    let args: Args = serde_json::from_value(args).map_err(|_| ())?;
    if args.environment == Some(0) {
        return Err(());
    }
    Ok(
        match crate::app::diagnostics::portainer::inventory(c, args.environment).await {
            Ok(data) => data,
            Err(_) => json!({"availability":"unavailable","items":[],"readOnly":true}),
        },
    )
}
