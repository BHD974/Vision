//! Additional read-only checks for RDT-Client and Gotify.
use super::*;

pub(super) async fn inspect(c: Shared) -> Vec<Value> {
    let (rdt, gotify) = tokio::join!(
        async {
            let configured = c.rdt.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::rdt::torrents(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("rdt", configured, configured, ok)
        },
        async {
            let configured = c.gotify.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::gotify::gateway_probe(&c))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("gotify", configured, configured, ok)
        }
    );
    vec![rdt, gotify]
}
