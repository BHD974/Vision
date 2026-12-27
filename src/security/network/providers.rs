//! Pin only the two approved catalog API hosts; never proxy or follow redirects.
use super::*;

pub(crate) async fn safe_catalog_client(host: &str) -> Result<reqwest::Client, ApiError> {
    if !matches!(host, "api.themoviedb.org" | "api4.thetvdb.com") {
        return Err(error(StatusCode::BAD_REQUEST, "Catalogue : hôte interdit"));
    }
    let addresses: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(4), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Catalogue : résolution expirée"))?
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Catalogue : résolution impossible"))?
            .collect();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| !super::public_metadata_ip(address.ip()))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Catalogue : adresse non publique refusée",
        ));
    }
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent(concat!(
            "Vision/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/BHD974/Vision)"
        ))
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Catalogue : client indisponible",
            )
        })
}

/// Fixed NVIDIA inference origin. Does not extend the catalog or private-service allowlists.
pub(crate) async fn safe_nvidia_client() -> Result<reqwest::Client, ApiError> {
    const HOST: &str = "integrate.api.nvidia.com";
    let unavailable = || error(StatusCode::BAD_GATEWAY, "NVIDIA : connexion indisponible");
    let addresses: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(4), tokio::net::lookup_host((HOST, 443)))
            .await
            .map_err(|_| unavailable())?
            .map_err(|_| unavailable())?
            .collect();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| !super::public_metadata_ip(address.ip()))
    {
        return Err(unavailable());
    }
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .resolve_to_addrs(HOST, &addresses)
        .build()
        .map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unknown_catalog_hosts_are_rejected_before_dns() {
        for host in [
            "localhost",
            "127.0.0.1",
            "api.themoviedb.org.evil.invalid",
            "api4.thetvdb.com.evil.invalid",
        ] {
            assert!(safe_catalog_client(host).await.is_err(), "{host}");
        }
    }
}
