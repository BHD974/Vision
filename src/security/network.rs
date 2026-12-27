use super::super::*;

pub(crate) fn private_target(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost")
        || host.eq_ignore_ascii_case("metadata.google.internal")
    {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return allowed_ip(ip);
    }
    !host.contains('.')
        && host.len() <= 63
        && !host.is_empty()
        && !host.starts_with('-')
        && !host.ends_with('-')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

// URL serialization brackets IPv6 literals. Validate the parsed address directly.
fn literal_ip(url: &url::Url) -> Option<IpAddr> {
    match url.host()? {
        url::Host::Ipv4(ip) => Some(IpAddr::V4(ip)),
        url::Host::Ipv6(ip) => Some(IpAddr::V6(ip)),
        url::Host::Domain(_) => None,
    }
}

/// Accepts private HTTP service origins without credentials or URL parameters.
pub(crate) fn valid_url(input: &str) -> bool {
    let Ok(url) = url::Url::parse(input) else {
        return false;
    };
    let private = match literal_ip(&url) {
        Some(ip) => allowed_ip(ip),
        None => url.host_str().is_some_and(private_target),
    };
    matches!(url.scheme(), "http" | "https")
        && private
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/"
}
pub(crate) fn allowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_broadcast()
                && !v.is_unspecified()
        }
        IpAddr::V6(v) => (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}
#[derive(Clone, Copy)]
pub(crate) enum NetworkPolicy {
    Production,
    #[cfg(test)]
    LoopbackTest,
}

impl NetworkPolicy {
    pub(crate) fn valid_url(self, input: &str) -> bool {
        match self {
            Self::Production => valid_url(input),
            #[cfg(test)]
            Self::LoopbackTest => {
                let Ok(url) = url::Url::parse(input) else {
                    return false;
                };
                matches!(url.scheme(), "http" | "https")
                    && url.host_str() == Some("127.0.0.1")
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
                    && url.path() == "/"
            }
        }
    }

    fn allowed_ip(self, ip: IpAddr) -> bool {
        match self {
            Self::Production => allowed_ip(ip),
            #[cfg(test)]
            Self::LoopbackTest => ip == IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        }
    }
}

fn all_allowed(policy: NetworkPolicy, addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty() && addresses.iter().all(|a| policy.allowed_ip(a.ip()))
}

// Resolve before sending credentials, reject mixed public/private DNS answers,
// then pin the verified address in the HTTP client to prevent DNS rebinding.
#[cfg(test)]
pub(crate) async fn safe_client(raw_url: &str) -> Result<reqwest::Client, ApiError> {
    safe_client_with_policy(raw_url, NetworkPolicy::Production).await
}

pub(crate) async fn safe_client_with_policy(
    raw_url: &str,
    policy: NetworkPolicy,
) -> Result<reqwest::Client, ApiError> {
    build_private_client(private_client_builder(raw_url, policy).await?)
}

/// The same private-origin and DNS pinning policy, with transport retries disabled.
pub(crate) async fn safe_command_client(
    raw_url: &str,
    policy: NetworkPolicy,
) -> Result<reqwest::Client, ApiError> {
    build_private_client(
        private_client_builder(raw_url, policy)
            .await?
            .retry(reqwest::retry::never()),
    )
}

fn build_private_client(builder: reqwest::ClientBuilder) -> Result<reqwest::Client, ApiError> {
    builder.build().map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Client HTTP indisponible",
        )
    })
}

mod destination;
pub(crate) use destination::private_destination;

async fn private_client_builder(
    raw_url: &str,
    policy: NetworkPolicy,
) -> Result<reqwest::ClientBuilder, ApiError> {
    let (host, address) = private_destination(raw_url, policy).await?;
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .resolve(&host, address)
        .tls_info(true))
}

/// A DNS-pinned, credential-free client for the fixed Deezer catalogue host.
pub(crate) async fn safe_deezer_client() -> Result<reqwest::Client, ApiError> {
    const HOST: &str = "api.deezer.com";
    let addresses: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(4), tokio::net::lookup_host((HOST, 443)))
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Deezer : DNS expiré"))?
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Deezer : DNS indisponible"))?
            .collect();
    if addresses.is_empty() || addresses.iter().any(|a| !public_metadata_ip(a.ip())) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Deezer : adresse réseau refusée",
        ));
    }
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent(concat!("ArrManager/", env!("CARGO_PKG_VERSION")))
        .resolve_to_addrs(HOST, &addresses)
        .build()
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Deezer : client indisponible",
            )
        })
}

const MUSICBRAINZ_HOST: &str = "musicbrainz.org";
const MUSICBRAINZ_PORT: u16 = 443;

/// Builds a pinned client for the fixed, public MusicBrainz metadata host.
///
/// This deliberately does not relax private-service NetworkPolicy validation.
/// No credentials are attached, redirects and proxies are disabled, and DNS
/// answers containing any non-public address are rejected.
pub(crate) async fn safe_musicbrainz_client() -> Result<reqwest::Client, ApiError> {
    let addresses: Vec<SocketAddr> = tokio::time::timeout(
        Duration::from_secs(4),
        tokio::net::lookup_host((MUSICBRAINZ_HOST, MUSICBRAINZ_PORT)),
    )
    .await
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résolution MusicBrainz expirée"))?
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résolution MusicBrainz impossible"))?
    .collect();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| !public_metadata_ip(address.ip()))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Adresse MusicBrainz non autorisée",
        ));
    }
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .user_agent(concat!(
            "ArrManager/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/BHD974/Vision)"
        ))
        .resolve_to_addrs(MUSICBRAINZ_HOST, &addresses)
        .build()
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Client MusicBrainz indisponible",
            )
        })
}

/// Only preapproved Wikimedia hosts may receive external, credential-free reads.
pub(crate) fn wikimedia_host_allowed(host: &str) -> bool {
    matches!(
        host,
        "en.wikipedia.org"
            | "fr.wikipedia.org"
            | "es.wikipedia.org"
            | "it.wikipedia.org"
            | "de.wikipedia.org"
            | "www.wikidata.org"
    )
}

/// Resolve and pin every Wikimedia connection; reject private or mixed DNS.
pub(crate) async fn safe_wikimedia_client(host: &str) -> Result<reqwest::Client, ApiError> {
    if !wikimedia_host_allowed(host) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Wikimedia : domaine interdit",
        ));
    }
    let addresses: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(4), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Wikimedia : DNS expiré"))?
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Wikimedia : DNS indisponible"))?
            .collect();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| !public_metadata_ip(address.ip()))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Wikimedia : adresse refusée",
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
                "Client Wikimedia indisponible",
            )
        })
}

#[path = "network/providers.rs"]
mod providers;
pub(crate) use providers::{safe_catalog_client, safe_nvidia_client};

fn public_metadata_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && !ip.is_broadcast()
                && !ip.is_unspecified()
                && !ip.is_documentation()
                && octets[0] != 0
                && octets[0] < 240
                && !(octets[0] == 100 && (64..=127).contains(&octets[1]))
                && !(octets[0] == 198 && (18..=19).contains(&octets[1]))
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return public_metadata_ip(IpAddr::V4(mapped));
            }
            let segments = ip.segments();
            (segments[0] & 0xe000) == 0x2000
                && !(segments[0] == 0x2001 && segments[1] == 0x0db8)
                && segments[0] != 0x2002
        }
    }
}

#[cfg(test)]
mod musicbrainz_network_tests {
    use super::*;

    #[test]
    fn musicbrainz_dns_guard_rejects_private_and_special_addresses() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.100.100.200",
            "198.18.0.1",
            "192.0.2.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002:a00:1::1",
            "::192.168.1.1",
            "100.64.0.1",
            "100.127.255.254",
            "198.19.255.254",
            "224.0.0.1",
            "240.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            assert!(!public_metadata_ip(address.parse().unwrap()), "{address}");
        }
        assert!(public_metadata_ip("8.8.8.8".parse().unwrap()));
        assert!(public_metadata_ip("2606:4700:4700::1111".parse().unwrap()));
    }
}

#[cfg(test)]
#[path = "network_private_tests.rs"]
mod private_network_tests;

#[cfg(test)]
mod wikimedia_network_tests {
    use super::*;

    #[test]
    fn wikimedia_hosts_are_an_exact_allowlist() {
        assert!(wikimedia_host_allowed("fr.wikipedia.org"));
        assert!(wikimedia_host_allowed("www.wikidata.org"));
        for host in [
            "localhost",
            "127.0.0.1",
            "en.wikipedia.org.attacker.invalid",
            "api.wikimedia.org",
            "wikidata.org",
            "metadata.google.internal",
        ] {
            assert!(!wikimedia_host_allowed(host), "{host}");
        }
    }
}
