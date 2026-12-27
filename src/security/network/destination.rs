use super::*;

/// Returns the validated host and a single pinned socket for private transports.
pub(crate) async fn private_destination(
    raw_url: &str,
    policy: NetworkPolicy,
) -> Result<(String, SocketAddr), ApiError> {
    if !policy.valid_url(raw_url) {
        return Err(error(StatusCode::BAD_REQUEST, "Adresse Radarr interdite"));
    }
    let parsed = url::Url::parse(raw_url)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Adresse Radarr invalide"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Hôte Radarr absent"))?;
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Port Radarr absent"))?;
    let addresses: Vec<SocketAddr> = if let Some(ip) = literal_ip(&parsed) {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::time::timeout(
            Duration::from_secs(4),
            tokio::net::lookup_host((host, port)),
        )
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résolution DNS expirée"))?
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résolution DNS impossible"))?
        .collect()
    };
    if !all_allowed(policy, &addresses) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Destination réseau non autorisée",
        ));
    }
    Ok((host.to_owned(), addresses[0]))
}
