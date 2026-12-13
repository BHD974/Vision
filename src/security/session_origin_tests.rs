use super::*;

#[test]
fn origin_rejects_ambiguous_host_headers() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "vision.local:8080".parse().unwrap());
    headers.insert(header::ORIGIN, "http://vision.local:8080".parse().unwrap());
    assert!(origin_ok(&headers));

    headers.append(header::HOST, "attacker.invalid".parse().unwrap());
    assert!(!origin_ok(&headers));

    headers.remove(header::HOST);
    headers.insert(
        header::HOST,
        "vision.local:8080,attacker.invalid".parse().unwrap(),
    );
    assert!(!origin_ok(&headers));
}

#[test]
fn origin_rejects_missing_host_and_mismatched_port() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://vision.local:8080".parse().unwrap());
    assert!(!origin_ok(&headers));
    headers.insert(header::HOST, "vision.local:9090".parse().unwrap());
    assert!(!origin_ok(&headers));
    headers.insert(header::HOST, "vision.local:8080".parse().unwrap());
    assert!(origin_ok(&headers));
}

#[test]
fn origin_rejects_host_userinfo_and_url_delimiters() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://vision.local:8080".parse().unwrap());
    for host in [
        "attacker.invalid@vision.local:8080",
        "vision.local:8080/path",
        "vision.local:8080?query",
        "vision.local:8080#fragment",
        "vision.local:8080\\path",
    ] {
        headers.insert(header::HOST, host.parse().unwrap());
        assert!(!origin_ok(&headers), "accepted malformed Host: {host}");
    }
}
