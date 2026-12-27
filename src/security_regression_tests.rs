use super::*;

#[test]
fn url_validation_rejects_untrusted_schemes_and_credentials() {
    assert!(valid_url("http://radarr:7878"));
    assert!(valid_url("http://192.168.50.10:7878/"));
    assert!(valid_url("http://radarr:7878/"));
    for value in [
        "file:///etc/passwd",
        "ftp://radarr",
        "http://user:pass@radarr:7878",
        "http://radarr:7878/?key=secret",
        "http://radarr:7878/#fragment",
        "http://radarr:7878/admin",
        "not a url",
        "http://127.0.0.1:7878",
        "http://169.254.169.254/",
        "http://8.8.8.8:7878",
        "https://example.com/",
        "http://localhost:7878",
        "http://-radarr:7878",
        "http://radarr-:7878",
    ] {
        assert!(!valid_url(value), "unexpectedly accepted: {value}");
    }
}
#[test]
fn encrypted_settings_roundtrip_and_tampering_detection() {
    let settings = RadarrSettings {
        url: "http://radarr:7878".to_string(),
        api_key: "secret-api-key".to_string(),
    };
    let encrypted = encrypt(&settings, "a-long-random-administrator-token-123456789").unwrap();
    assert!(!String::from_utf8_lossy(&encrypted).contains("secret-api-key"));
    let restored = decrypt(&encrypted, "a-long-random-administrator-token-123456789").unwrap();
    assert_eq!(restored.url, settings.url);
    assert_eq!(restored.api_key, settings.api_key);
    assert!(decrypt(&encrypted, "incorrect-token").is_none());
    let mut corrupted = encrypted.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 1;
    assert!(decrypt(&corrupted, "a-long-random-administrator-token-123456789").is_none());
}
#[test]
fn legacy_settings_fixture_decodes_before_migration() {
    let token = "legacy-administrator-token-at-least-32-characters";
    let original = RadarrSettings {
        url: "http://sonarr:8989".into(),
        api_key: "legacy-private-key".into(),
    };
    // Generate the exact unversioned nonce + AES-GCM ciphertext used by earlier releases.
    let key = Sha256::digest(token.as_bytes());
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let nonce = [0x42u8; 12];
    let plaintext = serde_json::to_vec(&original).unwrap();
    let mut old_file = nonce.to_vec();
    old_file.extend(
        cipher
            .encrypt(Nonce::from_slice(&nonce), plaintext.as_ref())
            .unwrap(),
    );
    let restored = decrypt(&old_file, token).unwrap();
    assert_eq!(restored.url, original.url);
    assert_eq!(restored.api_key, original.api_key);
    assert!(decrypt(&old_file, "different-administrator-token").is_none());
}

#[test]
fn legacy_encryption_file_format_has_no_version_byte() {
    let settings = RadarrSettings {
        url: "http://radarr:7878".into(),
        api_key: "legacy-key".into(),
    };
    let token = "legacy-administrator-token-at-least-32-characters";
    let nonce = [0x61u8; 12];
    let key = Sha256::digest(token.as_bytes());
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let mut encrypted = nonce.to_vec();
    encrypted.extend(
        cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                serde_json::to_vec(&settings).unwrap().as_ref(),
            )
            .unwrap(),
    );
    assert!(encrypted.len() >= 28);
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&encrypted[..12]), &encrypted[12..])
        .unwrap();
    let restored: RadarrSettings = serde_json::from_slice(&plaintext).unwrap();
    assert_eq!(restored.url, settings.url);
    assert_eq!(restored.api_key, settings.api_key);
    assert!(decrypt(&encrypted, token).is_some());
}

#[tokio::test]
async fn encrypted_configuration_survives_file_reload() {
    let token = "a-stable-administrator-token-at-least-32-characters";
    let settings = RadarrSettings {
        url: "http://radarr:7878".into(),
        api_key: "private-key".into(),
    };
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let filename = format!(
        "arrmanager-vision-test-{:x}-{:x}.enc",
        u64::from_le_bytes(random[..8].try_into().unwrap()),
        u64::from_le_bytes(random[8..].try_into().unwrap())
    );
    let path = std::env::temp_dir().join(filename);
    let encrypted = encrypt(&settings, token).unwrap();
    tokio::fs::write(&path, &encrypted).await.unwrap();
    let reloaded = tokio::fs::read(&path).await.unwrap();
    tokio::fs::remove_file(&path).await.unwrap();
    let restored = decrypt(&reloaded, token).unwrap();
    assert_eq!(restored.url, settings.url);
    assert_eq!(restored.api_key, settings.api_key);
    assert!(decrypt(&reloaded, "a-different-administrator-token-123456789").is_none());
}
#[test]
fn rejects_public_and_special_network_addresses() {
    for addr in [
        "127.0.0.1",
        "169.254.169.254",
        "8.8.8.8",
        "0.0.0.0",
        "::1",
        "fe80::1",
    ] {
        assert!(!allowed_ip(addr.parse().unwrap()), "accepted {addr}");
    }
    assert!(allowed_ip("192.168.50.10".parse().unwrap()));
    assert!(allowed_ip("172.18.0.5".parse().unwrap()));
}
#[test]
fn secure_cookie_requires_same_origin_https() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "arr.example:443".parse().unwrap());
    headers.insert(header::ORIGIN, "https://arr.example".parse().unwrap());
    assert!(origin_ok(&headers));
    assert!(secure_request(&headers));
    headers.insert(header::ORIGIN, "http://arr.example:443".parse().unwrap());
    assert!(origin_ok(&headers));
    assert!(!secure_request(&headers));
    headers.insert("x-forwarded-proto", "https".parse().unwrap());
    assert!(!secure_request(&headers));
}
#[test]
fn origin_header_rejects_paths_queries_and_fragments_but_referer_accepts_paths() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "vision.example:443".parse().unwrap());
    for invalid in [
        "https://vision.example/private",
        "https://vision.example/?token=hidden",
        "https://vision.example/#fragment",
        "https://vision.example@evil.example",
        "null",
    ] {
        headers.insert(header::ORIGIN, invalid.parse().unwrap());
        assert!(!origin_ok(&headers), "accepted invalid Origin: {invalid}");
    }
    headers.remove(header::ORIGIN);
    headers.insert(
        header::REFERER,
        "https://vision.example/dashboard?tab=overview"
            .parse()
            .unwrap(),
    );
    assert!(origin_ok(&headers));
    headers.insert(header::ORIGIN, "https://evil.example/".parse().unwrap());
    assert!(!origin_ok(&headers), "Referer must not override Origin");
}

#[test]
fn origin_checks_reject_cross_site_requests() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "192.168.50.10:18765".parse().unwrap());
    headers.insert(
        header::ORIGIN,
        "http://192.168.50.10:18765".parse().unwrap(),
    );
    assert!(origin_ok(&headers));
    headers.insert(header::ORIGIN, "http://evil.example:18765".parse().unwrap());
    assert!(!origin_ok(&headers));
    headers.insert(
        header::ORIGIN,
        "http://192.168.50.10:18766".parse().unwrap(),
    );
    assert!(!origin_ok(&headers));
    headers.remove(header::ORIGIN);
    assert!(!origin_ok(&headers));
}
#[tokio::test]
async fn admin_session_revocation_and_expiry() {
    let secret = "stable-private-server-key-at-least-32-characters".to_string();
    let config = Config {
        network_policy: NetworkPolicy::Production,
        theme_dir: PathBuf::from("/tmp/unused-theme-studio"),
        gateway: crate::gateway::GatewayState::new(
            PathBuf::from("/tmp/unused-gateway.json"),
            Default::default(),
        ),
        theme_lock: tokio::sync::Mutex::new(()),
        plex: RwLock::new(None),
        plex_file: PathBuf::from("/tmp/unused-plex.enc"),
        jellyfin: RwLock::new(None),
        jellyfin_file: PathBuf::from("/tmp/unused-jellyfin.enc"),
        whisparr: RwLock::new(None),
        whisparr_file: PathBuf::from("/tmp/unused-whisparr.enc"),
        quven: RwLock::new(None),
        quven_file: PathBuf::from("/tmp/unused-quven.enc"),
        quven_mcp: RwLock::new(None),
        quven_mcp_file: PathBuf::from("/tmp/unused-quven-mcp.enc"),
        quven_mcp_write_lock: tokio::sync::Mutex::new(()),
        quven_mcp_revision: std::sync::atomic::AtomicU64::new(0),
        rdt: RwLock::new(None),
        rdt_file: PathBuf::from("/tmp/unused-rdt.enc"),
        tdarr: RwLock::new(None),
        tdarr_file: PathBuf::from("/tmp/unused-tdarr.enc"),
        seerr: RwLock::new(None),
        seerr_file: PathBuf::from("/tmp/unused-seerr.enc"),
        lidarr: RwLock::new(None),
        lidarr_file: PathBuf::from("/tmp/unused-lidarr.enc"),
        musicbrainz_gate: tokio::sync::Mutex::new(None),
        deezer_gate: tokio::sync::Mutex::new(None),
        deezer: RwLock::new(crate::deezer::DeezerSettings::default()),
        deezer_file: PathBuf::from("/tmp/unused-deezer.json"),
        deezer_write_lock: tokio::sync::Mutex::new(()),
        music_cache: tokio::sync::Mutex::new(std::collections::HashMap::new()),
        lidarr_pending: std::sync::Mutex::new(std::collections::HashSet::new()),
        seerr_request_lock: tokio::sync::Mutex::new(()),
        gotify: RwLock::new(None),
        gotify_file: PathBuf::from("/tmp/unused-gotify.enc"),
        recent_plex_lock: tokio::sync::Mutex::new(()),
        notification_preferences_lock: tokio::sync::Mutex::new(()),
        tdarr_cache: crate::tdarr::cache::StatisticsCache::default(),
        quven_cache: crate::quven::cache::QuvenCache::default(),
        quality_lock: tokio::sync::Mutex::new(()),
        dsm_capacity_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        unraid_save_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        truenas_save_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        nas_monitor_lock: tokio::sync::Mutex::new(()),
        movie_candidate_cache: tokio::sync::Mutex::new(None),
        series_candidate_cache: tokio::sync::Mutex::new(None),
        special_hotfolder: RwLock::new(SpecialHotfolderSettings::default()),
        special_hotfolder_file: PathBuf::from("/tmp/unused-special-hotfolder.json"),
        sonarr_storage_scan: tokio::sync::Mutex::new(None),
        sonarr: RwLock::new(None),
        sonarr_file: PathBuf::from("/tmp/unused-sonarr.enc"),
        prowlarr: RwLock::new(None),
        prowlarr_file: PathBuf::from("/tmp/unused-prowlarr.enc"),
        settings: RwLock::new(None),
        access_token: Some(secret),
        file: PathBuf::from("/tmp/unused-radarr.enc"),
        admin: RwLock::new(None),
        admin_file: PathBuf::from("/tmp/unused-admin.json"),
        login_failures: tokio::sync::Mutex::new(
            crate::security::login_attempts::LoginAttempts::default(),
        ),
        trusted_proxy: None,
    };
    let admin = Admin {
        username: "admin".into(),
        password_hash: "unused".into(),
        session_version: 1,
    };
    let mut headers = HeaderMap::new();
    let cookie = cookie_header(&config, 1, true, false).unwrap();
    headers.insert(
        header::COOKIE,
        cookie.split(';').next().unwrap().parse().unwrap(),
    );
    assert!(session_ok(&headers, &config, &admin));
    let revoked = Admin {
        session_version: 2,
        ..admin.clone()
    };
    assert!(!session_ok(&headers, &config, &revoked));
    headers.insert(
        header::COOKIE,
        format!(
            "arr_session=1.{}.{}",
            now().saturating_sub(1),
            sign(
                config.access_token.as_deref().unwrap(),
                &format!("1.{}", now().saturating_sub(1))
            )
            .unwrap()
        )
        .parse()
        .unwrap(),
    );
    assert!(!session_ok(&headers, &config, &admin));
}
#[test]
fn admin_password_hash_and_session_signature() {
    let hash = Argon2::default()
        .hash_password(b"example-long-password")
        .unwrap()
        .to_string();
    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    let second = Argon2::default()
        .hash_password(b"example-long-password")
        .unwrap()
        .to_string();
    assert_ne!(hash, second);
    let parsed = PasswordHash::new(&hash).unwrap();
    assert!(Argon2::default()
        .verify_password(b"example-long-password", &parsed)
        .is_ok());
    assert!(Argon2::default()
        .verify_password(b"incorrect-password", &parsed)
        .is_err());
    assert_eq!(sign("secret", "1.12345"), sign("secret", "1.12345"));
    assert_ne!(sign("secret", "1.12345"), sign("secret", "2.12345"));
    assert_ne!(sign("secret", "1.12345"), sign("other-secret", "1.12345"));
}
#[test]
fn signing_without_server_secret_fails_closed() {
    let mut config = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
    let state = Arc::get_mut(&mut config).unwrap();
    state.access_token = None;
    assert!(cookie_header(state, 1, false, false).is_err());
    assert!(!session_ok(
        &HeaderMap::new(),
        state,
        &Admin {
            username: "admin".into(),
            password_hash: "unused".into(),
            session_version: 1,
        }
    ));
}

#[test]
fn bearer_token_comparison() {
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"abcd"));
}
