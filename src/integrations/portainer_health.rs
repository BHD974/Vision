use super::*;
use crate::gateway::inventory::Observation;

/// Reads configuration locally and optionally performs a bounded read-only check.
pub(crate) async fn inspect(config: &Shared, live: bool) -> Observation {
    let settings = match SETTINGS.load::<Settings>(config).await {
        Ok(Some(settings)) => settings,
        Ok(None) => return Observation::Absent,
        Err(_) => return Observation::Unknown,
    };
    if !live {
        return Observation::Configured;
    }
    Observation::check(async {
        let client = Client::connect(config, &settings).await?;
        client.environments().await.map(|_| ())
    })
    .await
}
