use super::*;

#[cfg(test)]
#[test]
fn sonarr_search_error_messages_distinguish_auth_route_and_rate_limit() {
    for (status, expected) in [
        (StatusCode::UNAUTHORIZED, "authentification"),
        (StatusCode::FORBIDDEN, "authentification"),
        (StatusCode::NOT_FOUND, "introuvable"),
        (StatusCode::TOO_MANY_REQUESTS, "limite les recherches"),
        (StatusCode::BAD_REQUEST, "paramètres"),
        (StatusCode::SERVICE_UNAVAILABLE, "indisponible"),
    ] {
        let (code, Json(payload)) = sonarr_search_status_error(status);
        assert_eq!(code, StatusCode::BAD_GATEWAY);
        assert!(payload["error"].as_str().unwrap().contains(expected));
    }
}
#[cfg(test)]
#[test]
fn prowlarr_search_errors_are_actionable_without_leaking_upstream_bodies() {
    for (status, expected) in [
        (StatusCode::UNAUTHORIZED, "authentification"),
        (StatusCode::FORBIDDEN, "authentification"),
        (StatusCode::NOT_FOUND, "introuvable"),
        (StatusCode::TOO_MANY_REQUESTS, "limite les recherches"),
        (StatusCode::BAD_REQUEST, "paramètres"),
        (StatusCode::SERVICE_UNAVAILABLE, "indisponible"),
    ] {
        let (code, Json(payload)) = prowlarr_search_status_error(status);
        assert_eq!(code, StatusCode::BAD_GATEWAY);
        assert!(payload["error"].as_str().unwrap().contains(expected));
    }
}
#[cfg(test)]
mod vision_root_tests {
    use super::*;
    #[test]
    fn longest_root_with_boundary() {
        let roots = vec!["/films".into(), "/films/4k".into()];
        assert_eq!(
            resolve_movie_root(&json!({"path":"/films/4k/Movie"}), &roots),
            Some("/films/4k".into())
        );
        assert_eq!(
            resolve_movie_root(&json!({"path":"/films2/Movie"}), &roots),
            None
        );
    }
    #[test]
    fn windows_root() {
        assert_eq!(
            resolve_movie_root(&json!({"path":"D:\\Movies\\Film"}), &["d:/movies".into()]),
            Some("d:/movies".into())
        );
    }
}

#[cfg(test)]
mod network_policy_tests {
    use super::*;

    #[tokio::test]
    async fn loopback_policy_is_test_only_and_restricted() {
        let url = "http://127.0.0.1:12345";
        assert!(safe_client(url).await.is_err());
        assert!(safe_client_with_policy(url, NetworkPolicy::LoopbackTest)
            .await
            .is_ok());
        for forbidden in [
            "http://localhost:12345",
            "http://10.123.45.1",
            "http://127.0.0.1/path",
            "http://127.0.0.1/?query=1",
            "http://user@127.0.0.1",
        ] {
            assert!(!NetworkPolicy::LoopbackTest.valid_url(forbidden));
        }
    }
}
