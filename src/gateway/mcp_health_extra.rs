//! Additional live health checks reuse existing authenticated, read-only adapters.
use super::*;

pub(super) async fn inspect(c: Shared) -> Vec<Value> {
    let (tdarr, seerr, lidarr) = tokio::join!(
        async {
            let configured = c.tdarr.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::tdarr::server(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("tdarr", configured, configured, ok)
        },
        async {
            let configured = c.seerr.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::seerr::account(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("seerr", configured, configured, ok)
        },
        async {
            let configured = c.lidarr.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(
                    LIMIT,
                    crate::app::lidarr::gateway_library_summary(c.clone()),
                )
                .await
                .is_ok_and(|r| r.is_ok());
            result("lidarr", configured, configured, ok)
        }
    );
    vec![tdarr, seerr, lidarr]
}
