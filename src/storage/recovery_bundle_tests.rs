use super::*;
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let root = std::env::temp_dir().join(format!(
            "vision-recovery-bundle-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

#[tokio::test]
async fn composed_package_deduplicates_and_preserves_exact_bytes_and_absence() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let identity = json!({
        "plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null
    });
    let bytes = serde_json::to_vec(&identity).unwrap();
    let path = fixture.0.join("personal-identity.json");
    fs::write(&path, &bytes).unwrap();
    let sources = [
        Source::ArrSettings,
        Source::PersonalMemory,
        Source::PersonalHistory,
    ];
    let package = prepare_bundle(&c, &sources, flag()).await.unwrap();
    let document: Value = serde_json::from_slice(package.bytes()).unwrap();
    let manifest = &document["manifest"];
    assert_eq!(manifest["selectionComplete"], true);
    assert_eq!(manifest["crossSourceAtomic"], false);
    assert_eq!(manifest["providerHistoryComplete"], false);
    assert_eq!(manifest["requiresIndependentRepositoryKey"], true);
    let members = manifest["members"].as_array().unwrap();
    assert_eq!(members.len(), 10);
    let payloads = document["payloads"].as_array().unwrap();
    assert_eq!(payloads.len(), 1);
    assert_eq!(payloads[0]["member"], "personalIdentity");
    let restored = STANDARD
        .decode(payloads[0]["base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(restored, bytes);
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(members.iter().any(|m| m["state"] == "unconfigured"));
    assert!(members.iter().any(|m| m["state"] == "absentDocument"));
    assert!(!package.bytes().windows(12).any(|s| s == b"gateway.json"));
    let id = "a".repeat(64);
    assert!(package
        .verify_readback(&id, true, true, package.bytes())
        .is_ok());
    assert!(package
        .verify_readback(&id, false, true, package.bytes())
        .is_err());
    assert!(package
        .verify_readback(&id[..8], true, true, package.bytes())
        .is_err());
    let mut corrupt = package.bytes().to_vec();
    corrupt[0] ^= 1;
    assert!(package.verify_readback(&id, true, true, &corrupt).is_err());
}

#[tokio::test]
async fn refuses_empty_duplicate_corrupt_and_cancelled_selection() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let source = Source::PersonalMemory;
    assert!(prepare_bundle(&c, &[], flag()).await.is_err());
    assert!(prepare_bundle(&c, &[source, source], flag()).await.is_err());
    assert!(prepare_bundle(&c, &[source], flag()).await.is_err());
    fs::write(fixture.0.join("personal-memory.json"), b"broken").unwrap();
    assert!(prepare_bundle(&c, &[source], flag()).await.is_err());
    let cancelled = Arc::new(AtomicBool::new(true));
    assert!(prepare_bundle(&c, &[source], cancelled).await.is_err());
}

#[tokio::test]
async fn one_required_source_failure_rejects_entire_package() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    fs::write(
        fixture.0.join("personal-identity.json"),
        br#"{"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null}"#,
    )
    .unwrap();
    let selection = [Source::PersonalMemory, Source::GlobalPlayback];
    assert!(prepare_bundle(&c, &selection, flag()).await.is_err());
    let valid = prepare_bundle(&c, &[Source::PersonalMemory], flag()).await;
    assert!(valid.is_ok());
}

#[tokio::test]
async fn runner_frame_binds_exact_length_and_digest() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    fs::write(
        fixture.0.join("personal-identity.json"),
        br#"{"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null}"#,
    )
    .unwrap();
    let package = prepare_bundle(&c, &[Source::PersonalMemory], flag())
        .await
        .unwrap();
    let mut frame = Vec::new();
    package.write_runner_frame(&mut frame).unwrap();
    let newline = frame.iter().position(|byte| *byte == b'\n').unwrap();
    let header = format!(
        "VREC1 {} {}",
        package.bytes().len(),
        crate::security::crypto::lower_hex(&package.digest())
    );
    assert_eq!(&frame[..newline], header.as_bytes());
    assert_eq!(&frame[newline + 1..], package.bytes());
}

#[tokio::test]
async fn restore_envelope_accepts_exact_capture_and_rejects_hostile_changes() {
    use sha2::{Digest, Sha256};

    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let identity = br#"{"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null}"#;
    fs::write(fixture.0.join("personal-identity.json"), identity).unwrap();
    let package = prepare_bundle(&c, &[Source::PersonalMemory], flag())
        .await
        .unwrap();
    let restored = validate_restore_package(package.bytes(), &package.digest(), &flag()).unwrap();
    assert!(restored.sources() == [Source::PersonalMemory]);
    assert!(restored.member_selected(Member::PersonalMemory));
    assert!(restored.payload(Member::PersonalMemory).is_none());
    assert_eq!(
        restored.payload(Member::PersonalIdentity),
        Some(identity.as_slice())
    );
    assert!(!restored.requires_original_deployment_key());
    let evidence = restored.extract_isolated(None, flag()).unwrap();
    let evidence = serde_json::to_value(evidence).unwrap();
    assert_eq!(evidence["members"], json!(["personalIdentity"]));
    assert_eq!(evidence["bytes"], identity.len());
    assert_eq!(evidence["isolatedReadbackVerified"], true);
    assert_eq!(evidence["liveRestoreAllowed"], false);
    assert_eq!(evidence["playbackValidated"], false);
    assert_eq!(evidence["unverifiedHistoryConnections"], json!([]));
    assert!(!evidence.to_string().contains("plexAccountId"));
    assert_eq!(
        fs::read(fixture.0.join("personal-identity.json")).unwrap(),
        identity
    );
    assert!(validate_restore_package(package.bytes(), &[0; 32], &flag()).is_err());
    let cancelled = AtomicBool::new(true);
    assert!(validate_restore_package(package.bytes(), &package.digest(), &cancelled).is_err());

    let original: Value = serde_json::from_slice(package.bytes()).unwrap();
    let reject = |value: &Value| {
        let bytes = serde_json::to_vec(value).unwrap();
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        assert!(validate_restore_package(&bytes, &digest, &flag()).is_err());
    };
    let mut changed = original.clone();
    changed["manifest"]["schema"] = json!(2);
    reject(&changed);
    let mut changed = original.clone();
    changed["manifest"]["selectionComplete"] = json!(false);
    reject(&changed);
    let mut changed = original.clone();
    changed["manifest"]["members"][0]["member"] = json!("../admin.json");
    reject(&changed);
    let mut changed = original.clone();
    changed["manifest"]["members"][1] = changed["manifest"]["members"][0].clone();
    reject(&changed);
    let mut changed = original.clone();
    changed["manifest"]["members"][1]
        .as_object_mut()
        .unwrap()
        .remove("sha256");
    reject(&changed);
    let mut changed = original.clone();
    changed["manifest"]["members"][1]["state"] = json!("unconfigured");
    reject(&changed);
    let mut changed = original.clone();
    changed["payloads"][0]["base64"] = json!(STANDARD.encode(b"corrupted"));
    reject(&changed);
    let mut changed = original.clone();
    changed["payloads"][0]["path"] = json!("/config/admin.json");
    reject(&changed);
    let mut changed = original.clone();
    changed["payloads"] = json!([]);
    reject(&changed);
    let mut changed = original.clone();
    changed["payloads"] = json!([original["payloads"][0], original["payloads"][0]]);
    reject(&changed);
    let duplicate = format!(
        "{{\"manifest\":{},\"manifest\":{},\"payloads\":{}}}",
        original["manifest"], original["manifest"], original["payloads"]
    );
    let digest: [u8; 32] = Sha256::digest(duplicate.as_bytes()).into();
    assert!(validate_restore_package(duplicate.as_bytes(), &digest, &flag()).is_err());
}

#[tokio::test]
async fn restore_owner_checks_require_original_key_and_archived_identity() {
    use crate::{models::RadarrSettings, security::crypto::encrypt_typed};
    use sha2::{Digest, Sha256};

    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let key = c.access_token.as_deref().unwrap();
    let settings = RadarrSettings {
        url: "https://example.invalid".into(),
        api_key: "fixture".into(),
    };
    let ciphertext = encrypt_typed(&settings, key, b"settings").unwrap();
    fs::write(&c.file, &ciphertext).unwrap();
    *c.settings.write().await = Some(settings);
    let identity = json!({"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null});
    let memory = json!({
        "version":1,"revision":1,"statement":{"identity":identity,
        "updated_at":1,"entry":{"audioLanguage":"fr","seasonPolicy":null,
        "preferredGenres":[],"avoidedGenres":[]}}
    });
    let identity_path = fixture.0.join("personal-identity.json");
    fs::write(&identity_path, serde_json::to_vec(&identity).unwrap()).unwrap();
    fs::write(
        fixture.0.join("personal-memory.json"),
        serde_json::to_vec(&memory).unwrap(),
    )
    .unwrap();
    let package = prepare_bundle(&c, &[Source::ArrSettings, Source::PersonalMemory], flag())
        .await
        .unwrap();
    let restored = validate_restore_package(package.bytes(), &package.digest(), &flag()).unwrap();
    assert!(restored.requires_original_deployment_key());
    assert!(restored.extract_isolated(None, flag()).is_err());
    assert!(restored
        .validate_settings_and_memory(None, &flag())
        .is_err());
    assert!(restored
        .validate_settings_and_memory(Some("wrong-fixture-key"), &flag())
        .is_err());
    assert!(restored
        .validate_settings_and_memory(Some(key), &AtomicBool::new(true))
        .is_err());
    // Changes in active state must not influence the archived validation.
    *c.settings.write().await = None;
    fs::remove_file(&identity_path).unwrap();
    restored
        .validate_settings_and_memory(Some(key), &flag())
        .unwrap();
    assert_eq!(fs::read(&c.file).unwrap(), ciphertext);
    assert!(!identity_path.exists());

    let original: Value = serde_json::from_slice(package.bytes()).unwrap();
    let reject_owner = |member: &str, bytes: &[u8]| {
        let mut changed = original.clone();
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let record = changed["manifest"]["members"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|record| record["member"] == member)
            .unwrap();
        record["sha256"] = json!(crate::security::crypto::lower_hex(&digest));
        record["bytes"] = json!(bytes.len());
        let payload = changed["payloads"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|payload| payload["member"] == member)
            .unwrap();
        payload["base64"] = json!(STANDARD.encode(bytes));
        let encoded = serde_json::to_vec(&changed).unwrap();
        let digest: [u8; 32] = Sha256::digest(&encoded).into();
        let structurally_valid = validate_restore_package(&encoded, &digest, &flag()).unwrap();
        assert!(structurally_valid
            .validate_settings_and_memory(Some(key), &flag())
            .is_err());
    };
    let mut stale = memory;
    stale["statement"]["identity"]["plexAccountId"] = json!(43);
    reject_owner("personalMemory", &serde_json::to_vec(&stale).unwrap());
    let mut broken = ciphertext.clone();
    broken[20] ^= 1;
    reject_owner("radarr", &broken);
    let wrong_purpose = encrypt_typed(
        &json!({"url":"https://example.invalid","api_key":"fixture"}),
        key,
        b"quven-mcp-settings",
    )
    .unwrap();
    reject_owner("radarr", &wrong_purpose);
}

#[tokio::test]
async fn restore_history_distinguishes_archived_binding_from_missing_settings() {
    use crate::{models::RadarrSettings, security::crypto::encrypt_typed};
    use sha2::{Digest, Sha256};

    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let key = c.access_token.as_deref().unwrap();
    let settings = RadarrSettings {
        url: "https://example.invalid".into(),
        api_key: "fixture".into(),
    };
    let connection = crate::gateway::history_fingerprint(&settings).unwrap();
    let ciphertext = encrypt_typed(&settings, key, b"settings").unwrap();
    fs::write(&c.plex_file, &ciphertext).unwrap();
    *c.plex.write().await = Some(settings);
    let identity = json!({"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null});
    let index = json!({"identity":identity,"connection":connection,"events":[],
        "updated_at":1,"truncated":false,"next_page":0});
    fs::write(
        fixture.0.join("personal-identity.json"),
        serde_json::to_vec(&identity).unwrap(),
    )
    .unwrap();
    let path = fixture.0.join("personal-plex-index.json");
    fs::write(&path, serde_json::to_vec(&index).unwrap()).unwrap();
    let sources = [Source::PersonalHistory, Source::MediaSettings];
    let full = prepare_bundle(&c, &sources, flag()).await.unwrap();
    let partial = prepare_bundle(&c, &[Source::PersonalHistory], flag())
        .await
        .unwrap();
    *c.plex.write().await = None;
    let restored = validate_restore_package(full.bytes(), &full.digest(), &flag()).unwrap();
    assert!(restored
        .validate_history(Some(key), &flag())
        .unwrap()
        .is_empty());
    let restored = validate_restore_package(partial.bytes(), &partial.digest(), &flag()).unwrap();
    let unverified = restored.validate_history(None, &flag()).unwrap();
    assert!(unverified == [Member::PersonalPlexIndex]);
    let evidence = restored.extract_isolated(None, flag()).unwrap();
    let evidence = serde_json::to_value(evidence).unwrap();
    assert_eq!(
        evidence["unverifiedHistoryConnections"],
        json!(["personalPlexIndex"])
    );
    let mut forged: Value = serde_json::from_slice(full.bytes()).unwrap();
    let mut stale = index;
    stale["connection"] = json!("f".repeat(64));
    let bytes = serde_json::to_vec(&stale).unwrap();
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let record = forged["manifest"]["members"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|record| record["member"] == "personalPlexIndex")
        .unwrap();
    record["sha256"] = json!(crate::security::crypto::lower_hex(&digest));
    record["bytes"] = json!(bytes.len());
    let payload = forged["payloads"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|payload| payload["member"] == "personalPlexIndex")
        .unwrap();
    payload["base64"] = json!(STANDARD.encode(&bytes));
    let encoded = serde_json::to_vec(&forged).unwrap();
    let digest: [u8; 32] = Sha256::digest(&encoded).into();
    let restored = validate_restore_package(&encoded, &digest, &flag()).unwrap();
    assert!(restored.validate_history(Some(key), &flag()).is_err());
    assert_eq!(fs::read(&c.plex_file).unwrap(), ciphertext);
}
