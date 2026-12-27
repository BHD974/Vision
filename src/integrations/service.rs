#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Service {
    Radarr,
    Sonarr,
    Prowlarr,
    Plex,
    Quven,
    Tdarr,
    Rdt,
    Gotify,
    Seerr,
    Lidarr,
    HomeAssistant,
}

impl Service {
    #[allow(dead_code)] // Reserved service metadata for upcoming integrations.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Radarr => "Radarr",
            Self::Sonarr => "Sonarr",
            Self::Prowlarr => "Prowlarr",
            Self::Plex => "Plex",
            Self::Quven => "Quven",
            Self::Tdarr => "Tdarr",
            Self::Rdt => "RDT-Client",
            Self::Gotify => "Gotify",
            Self::Seerr => "Seerr",
            Self::Lidarr => "Lidarr",
            Self::HomeAssistant => "Home Assistant",
        }
    }

    pub(crate) fn api_version(self) -> &'static str {
        match self {
            Self::Radarr | Self::Sonarr => "v3",
            Self::Prowlarr | Self::Lidarr => "v1",
            Self::Plex => "",
            Self::Quven => "v1",
            Self::Tdarr => "v2",
            Self::Rdt | Self::Gotify => "",
            Self::Seerr => "v1",
            Self::HomeAssistant => "",
        }
    }

    #[allow(dead_code)] // Persisted filename contract remains part of Service.
    pub(crate) fn filename(self) -> &'static str {
        match self {
            Self::Radarr => "radarr.enc",
            Self::Sonarr => "sonarr.enc",
            Self::Prowlarr => "prowlarr.enc",
            Self::Plex => "plex.enc",
            Self::Quven => "quven.enc",
            Self::Tdarr => "tdarr.enc",
            Self::Rdt => "rdt.enc",
            Self::Gotify => "gotify.enc",
            Self::Seerr => "seerr.enc",
            Self::Lidarr => "lidarr.enc",
            Self::HomeAssistant => "home-assistant.enc",
        }
    }

    pub(crate) fn probe_path(self) -> &'static str {
        match self {
            Self::Radarr | Self::Sonarr | Self::Prowlarr | Self::Lidarr => "system/status",
            Self::Plex => "/",
            Self::Quven => "server",
            Self::Tdarr => "status",
            Self::Rdt => "IsLoggedIn",
            Self::Gotify => "version",
            Self::Seerr => "auth/me",
            Self::HomeAssistant => "/api/",
        }
    }

    pub(crate) fn status_path(self) -> String {
        match self {
            Self::Radarr | Self::Sonarr | Self::Prowlarr | Self::Lidarr => {
                format!("/api/{}/{}", self.api_version(), self.probe_path())
            }
            Self::Plex => self.probe_path().to_owned(),
            Self::Quven => "/api/integration/v1/server".to_owned(),
            Self::Tdarr => "/api/v2/status".to_owned(),
            Self::Rdt => "/Api/Authentication/IsLoggedIn".to_owned(),
            Self::Gotify => "/version".to_owned(),
            Self::Seerr => "/api/v1/auth/me".to_owned(),
            Self::HomeAssistant => self.probe_path().to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_definitions_keep_existing_urls_and_storage_names() {
        assert_eq!(Service::Radarr.label(), "Radarr");
        assert_eq!(Service::Sonarr.label(), "Sonarr");
        assert_eq!(Service::Prowlarr.label(), "Prowlarr");
        assert_eq!(Service::Plex.label(), "Plex");
        assert_eq!(Service::Quven.label(), "Quven");
        for (service, filename, path) in [
            (Service::Radarr, "radarr.enc", "/api/v3/system/status"),
            (Service::Sonarr, "sonarr.enc", "/api/v3/system/status"),
            (Service::Prowlarr, "prowlarr.enc", "/api/v1/system/status"),
            (Service::Plex, "plex.enc", "/"),
            (Service::Quven, "quven.enc", "/api/integration/v1/server"),
            (Service::Gotify, "gotify.enc", "/version"),
            (Service::Seerr, "seerr.enc", "/api/v1/auth/me"),
            (Service::Lidarr, "lidarr.enc", "/api/v1/system/status"),
        ] {
            assert_eq!(service.filename(), filename);
            assert_eq!(service.status_path(), path);
        }
    }
}
