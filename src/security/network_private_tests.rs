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

#[tokio::test]
async fn private_ipv6_origins_use_the_same_policy_as_resolved_addresses() {
    let origin = "http://[fd00::10]:7878/";
    assert!(valid_url(origin));
    assert!(safe_client(origin).await.is_ok());
    for origin in [
        "http://[::1]/",
        "http://[::]/",
        "http://[fe80::1]/",
        "http://[::ffff:10.0.0.1]/",
        "http://[2001:db8::1]/",
        "http://[fd00::10]/path",
        "http://[fd00::10]/#fragment",
    ] {
        assert!(!valid_url(origin));
    }
}

#[test]
fn every_dns_answer_must_be_allowed() {
    let policy = NetworkPolicy::Production;
    let private = "10.0.0.1:80".parse().unwrap();
    let ula = "[fd00::1]:80".parse().unwrap();
    let public = "192.0.2.1:80".parse().unwrap();
    assert!(!all_allowed(policy, &[]));
    assert!(all_allowed(policy, &[private, ula]));
    assert!(!all_allowed(policy, &[private, public]));
    assert!(!all_allowed(policy, &[public, ula]));
}

#[tokio::test]
async fn internal_client_returns_redirect_without_following_it() {
    use axum::{response::Redirect, routing::get, Router};

    let app = Router::new()
        .route("/", get(|| async { Redirect::temporary("/next") }))
        .route("/next", get(|| async { StatusCode::NO_CONTENT }));
    let (base, task) = crate::router_tests::test_server(app).await;
    let client = safe_client_with_policy(&base, NetworkPolicy::LoopbackTest)
        .await
        .unwrap();
    let response = client.get(base).send().await.unwrap();
    task.abort();
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
}
