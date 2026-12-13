//! Safe fixed-path Prowlarr and bounded Deezer probes.
use super::*;

pub(super) async fn inspect(c: Shared) -> Vec<Value> {
    let (prowlarr, deezer) = tokio::join!(
        async {
            let settings = c.prowlarr.read().await.clone();
            let configured = settings.is_some();
            let ok = if let Some(settings) = settings {
                tokio::time::timeout(
                    LIMIT,
                    crate::integration_settings::check_integration_connection(
                        &c,
                        &settings,
                        Service::Prowlarr,
                    ),
                )
                .await
                .is_ok_and(|r| r.is_ok())
            } else {
                false
            };
            result("prowlarr", configured, configured, ok)
        },
        async {
            let configured = c.deezer.read().await.enabled;
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::deezer::test(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("deezer", configured, configured, ok)
        }
    );
    vec![prowlarr, deezer]
}
