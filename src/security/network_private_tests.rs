use super::*;

#[test]
fn internal_services_allow_only_private_or_ula_targets() {
    for host in ["radarr", "192.168.1.10", "10.0.0.3", "fd00::10"] {
        assert!(private_target(host), "{host}");
    }
    for host in [
        "localhost",
        "metadata.google.internal",
        "127.0.0.1",
        "169.254.169.254",
        "8.8.8.8",
        "::ffff:192.168.1.10",
        "fe80::1",
    ] {
        assert!(!private_target(host), "{host}");
    }
}

#[test]
fn internal_connections_reject_special_addresses_even_after_dns_resolution() {
    for address in [
        "127.0.0.1",
        "169.254.169.254",
        "100.100.100.100",
        "198.18.0.1",
        "::ffff:192.168.1.10",
        "::1",
        "fe80::1",
        "8.8.8.8",
    ] {
        assert!(!allowed_ip(address.parse().unwrap()), "{address}");
    }
    assert!(allowed_ip("192.168.1.10".parse().unwrap()));
    assert!(allowed_ip("fd00::10".parse().unwrap()));
}

#[test]
fn internal_url_validation_excludes_credentials_and_untrusted_origins() {
    assert!(valid_url("http://radarr:7878/"));
    for url in [
        "http://localhost:7878/",
        "http://127.0.0.1:7878/",
        "http://169.254.169.254/",
        "http://user:password@radarr:7878/",
        "http://radarr:7878/?apiKey=secret",
        "https://example.com/",
    ] {
        assert!(!valid_url(url), "{url}");
    }
}
