//! Read-only Portainer inventory and exact container diagnostics for scoped clients.
use super::*;
use crate::app::diagnostics::portainer::operational;

pub(super) fn schema() -> Value {
    operational::schema()
}

pub(super) async fn inspect(c: &Shared, args: Value) -> Result<Value, ()> {
    let args = operational::parse(args).ok_or(())?;
    Ok(operational::read(c, args).await)
}

#[test]
fn map_catalog_advertises_observation_without_delegated_commands() {
    let (_, scope, description) = TOOLS
        .iter()
        .find(|(name, _, _)| *name == "vision_portainer")
        .unwrap();
    assert_eq!(*scope, "portainer");
    assert!(description.contains("topology"));
    assert!(!description.contains("delegationPreflight"));
}
