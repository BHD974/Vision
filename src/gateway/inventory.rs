use super::*;
use crate::{app::diagnostics::portainer, downloads::download_station};

/// Separates unreadable settings from missing configuration and failed probes.
pub(crate) enum Observation {
    Unknown,
    Absent,
    Configured,
    Reachable,
    Unavailable,
}

impl Observation {
    /// Bounds the entire remote check without exposing upstream errors.
    pub(crate) async fn check(
        read: impl std::future::Future<Output = Result<(), ApiError>>,
    ) -> Self {
        match tokio::time::timeout(std::time::Duration::from_secs(8), read).await {
            Ok(Ok(())) => Self::Reachable,
            _ => Self::Unavailable,
        }
    }

    fn report(self, name: &str) -> Value {
        let (configured, attempted, status) = match self {
            Self::Unknown => (None, false, "unknown"),
            Self::Absent => (Some(false), false, "notConfigured"),
            Self::Configured => (Some(true), false, "notProbed"),
            Self::Reachable => (Some(true), true, "reachable"),
            Self::Unavailable => (Some(true), true, "unavailable"),
        };
        json!({"name":name,"configured":configured,"probePerformed":attempted,
            "status":status,"credentialsExposed":false})
    }
}

pub(super) async fn inspect(c: &Shared, live: bool) -> [Value; 2] {
    let (containers, tasks) = tokio::join!(
        portainer::health::inspect(c, live),
        download_station::health::inspect(c, live)
    );
    [
        containers.report("portainer"),
        tasks.report("downloadStation"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_settings_are_neither_absent_nor_failed_probes() {
        let unknown = Observation::Unknown.report("downloadStation");
        assert!(unknown["configured"].is_null());
        assert_eq!(unknown["probePerformed"], false);
        assert_eq!(Observation::Absent.report("portainer")["configured"], false);
        let local = Observation::Configured.report("portainer");
        assert_eq!(local["configured"], true);
        assert_eq!(local["status"], "notProbed");
        let failed = Observation::Unavailable.report("downloadStation");
        assert_eq!(failed["configured"], true);
        assert_eq!(failed["probePerformed"], true);
        assert_eq!(failed["status"], "unavailable");
    }
}
