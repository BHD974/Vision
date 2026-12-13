use super::*;

#[test]
fn session_cookie_parser_rejects_duplicate_values() {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        "theme=dark; arr_session=valid".parse().unwrap(),
    );
    assert_eq!(unique_session_cookie(&headers), Some("valid"));
    headers.insert(
        header::COOKIE,
        "arr_session=valid; arr_session=attacker".parse().unwrap(),
    );
    assert_eq!(unique_session_cookie(&headers), None);
}

#[test]
fn duplicate_cookie_header_fields_are_rejected() {
    let mut headers = HeaderMap::new();
    headers.append(header::COOKIE, "arr_session=first".parse().unwrap());
    headers.append(header::COOKIE, "arr_session=second".parse().unwrap());
    assert_eq!(unique_session_cookie(&headers), None);
}

#[test]
fn session_cookie_parser_handles_missing_and_invalid_values() {
    let mut headers = HeaderMap::new();
    assert_eq!(unique_session_cookie(&headers), None);
    headers.insert(header::COOKIE, "theme=dark".parse().unwrap());
    assert_eq!(unique_session_cookie(&headers), None);
}
