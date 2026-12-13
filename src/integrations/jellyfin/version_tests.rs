use super::*;

#[test]
fn jellyfin_authorization_uses_compiled_vision_version() {
    let settings = RadarrSettings {
        url: "http://192.168.1.20:8096/".into(),
        api_key: "test-only-token".into(),
    };
    let auth = authorization(&settings).unwrap();
    let text = auth.to_str().unwrap();
    assert!(text.contains(&format!("Version=\"{}\"", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains("Token=\"test-only-token\""));
    assert!(auth.is_sensitive());
}
