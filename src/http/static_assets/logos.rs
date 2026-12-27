use super::*;

// Only explicit bundled artwork routes are exposed.
macro_rules! service_logo_handler {
    ($name:ident, $file:literal) => {
        pub(crate) async fn $name() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
            (
                [
                    (header::CONTENT_TYPE, "image/png"),
                    (header::CACHE_CONTROL, "public, max-age=86400"),
                ],
                include_bytes!($file),
            )
        }
    };
}

service_logo_handler!(service_logo_radarr, "../../service-logos/radarr.png");
service_logo_handler!(service_logo_sonarr, "../../service-logos/sonarr.png");
service_logo_handler!(service_logo_prowlarr, "../../service-logos/prowlarr.png");
service_logo_handler!(service_logo_plex, "../../service-logos/plex.png");
service_logo_handler!(service_logo_quven, "../../service-logos/quven.png");
service_logo_handler!(service_logo_tdarr, "../../service-logos/tdarr.png");
service_logo_handler!(service_logo_rdtclient, "../../service-logos/rdtclient.png");
service_logo_handler!(service_logo_seerr, "../../service-logos/seerr.png");
service_logo_handler!(service_logo_lidarr, "../../service-logos/lidarr.png");
service_logo_handler!(service_logo_gotify, "../../service-logos/gotify.png");
service_logo_handler!(
    service_logo_qbittorrent,
    "../../service-logos/qbittorrent.png"
);
service_logo_handler!(
    service_logo_transmission,
    "../../service-logos/transmission.png"
);
service_logo_handler!(
    service_logo_download_station,
    "../../service-logos/download-station.png"
);
service_logo_handler!(service_logo_portainer, "../../service-logos/portainer.png");
service_logo_handler!(service_logo_deezer, "../../service-logos/deezer.png");
service_logo_handler!(service_logo_jellyfin, "../../service-logos/jellyfin.png");
service_logo_handler!(service_logo_whisparr, "../../service-logos/whisparr.png");
service_logo_handler!(service_logo_synology, "../../service-logos/synology.png");
service_logo_handler!(service_logo_unraid, "../../service-logos/unraid.png");
service_logo_handler!(service_logo_truenas, "../../service-logos/truenas.png");
