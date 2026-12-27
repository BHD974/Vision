use super::*;
use crate::storage::recovery_bundle::{prepare_bundle, Source};
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let root = std::env::temp_dir().join(format!(
            "vision-recovery-transport-{:032x}",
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

#[tokio::test]
async fn verifies_exact_frame_and_rejects_mismatched_receipts() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    fs::write(
        fixture.0.join("personal-identity.json"),
        br#"{"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null}"#,
    )
    .unwrap();
    let package = prepare_bundle(
        &c,
        &[Source::PersonalMemory],
        Arc::new(AtomicBool::new(false)),
    )
    .await
    .unwrap();
    let repository_id = "b".repeat(64);
    let request_id = "c".repeat(32);
    let mut expected = format!(
        "VREC3 {} {} {} {}\n",
        package.bytes().len(),
        crate::security::crypto::lower_hex(&package.digest()),
        repository_id,
        request_id
    )
    .into_bytes();
    expected.extend_from_slice(package.bytes());
    let receipt = json!({
        "schema":1,"snapshotId":"a".repeat(64),"repositoryId":repository_id,
        "sha256":crate::security::crypto::lower_hex(&package.digest()),
        "bytes":package.bytes().len(),"readbackVerified":true
    });
    let (client, mut server) = UnixStream::pair().unwrap();
    let result = async {
        let mut received = Vec::new();
        server.read_to_end(&mut received).await.unwrap();
        assert_eq!(received, expected);
        server
            .write_all(&serde_json::to_vec(&receipt).unwrap())
            .await
            .unwrap();
        server.shutdown().await.unwrap();
    };
    let (verified, _) = tokio::join!(
        exchange(client, &package, &repository_id, &request_id),
        result
    );
    let verified = verified.unwrap();
    assert_eq!(verified.snapshot_id(), "a".repeat(64));
    assert_eq!(verified.bytes(), package.bytes().len());
    for (field, bad) in [
        ("schema", json!(2)),
        ("bytes", json!(0)),
        ("readbackVerified", json!(false)),
        ("sha256", json!("wrong")),
        ("snapshotId", json!("short")),
        ("repositoryId", json!("c".repeat(64))),
    ] {
        let mut modified = receipt.clone();
        modified[field] = bad;
        assert!(parse_receipt(
            &package,
            &repository_id,
            &serde_json::to_vec(&modified).unwrap()
        )
        .is_err());
    }
    assert!(parse_receipt(&package, &repository_id, b"").is_err());
}

#[tokio::test]
async fn repository_probe_is_fixed_and_validates_bounded_identity() {
    let identity = json!({
        "schema":1,"repositoryId":"b".repeat(64),"repositoryVersion":2
    });
    let (client, mut server) = UnixStream::pair().unwrap();
    let result = async {
        let mut received = Vec::new();
        server.read_to_end(&mut received).await.unwrap();
        assert_eq!(received, b"VPROBE1\n");
        server
            .write_all(&serde_json::to_vec(&identity).unwrap())
            .await
            .unwrap();
        server.shutdown().await.unwrap();
    };
    let (observed, _) = tokio::join!(probe_exchange(client), result);
    assert_eq!(json!(observed.unwrap()), identity);
    for (field, bad) in [
        ("schema", json!(2)),
        ("repositoryId", json!("short")),
        ("repositoryVersion", json!(3)),
        ("secret", json!("not accepted")),
    ] {
        let mut modified = identity.clone();
        modified[field] = bad;
        assert!(parse_identity(&serde_json::to_vec(&modified).unwrap()).is_err());
    }
    let (client, mut server) = UnixStream::pair().unwrap();
    let oversized = async {
        let mut received = Vec::new();
        server.read_to_end(&mut received).await.unwrap();
        server.write_all(&[b'x'; 1025]).await.unwrap();
        server.shutdown().await.unwrap();
    };
    let (observed, _) = tokio::join!(probe_exchange(client), oversized);
    assert!(observed.is_err());
}

#[tokio::test]
async fn exact_snapshot_verification_rejects_wrong_receipt() {
    let repository = "a".repeat(64);
    let snapshot = "b".repeat(64);
    let digest = "c".repeat(64);
    for matching in [true, false] {
        let (client, mut server) = UnixStream::pair().unwrap();
        let reply = async {
            let mut received = Vec::new();
            server.read_to_end(&mut received).await.unwrap();
            assert_eq!(
                received,
                format!("VVERIFY1 {repository} {snapshot} {digest} 100\n").as_bytes()
            );
            let receipt = json!({
                "schema":1,"repositoryId":repository,"sha256":digest,"bytes":100,
                "snapshotId":if matching { snapshot.clone() } else { "d".repeat(64) },
                "readbackVerified":true
            });
            server
                .write_all(&serde_json::to_vec(&receipt).unwrap())
                .await
                .unwrap();
            server.shutdown().await.unwrap();
        };
        let (observed, _) = tokio::join!(
            verify_exchange(client, &repository, &snapshot, &digest, 100),
            reply
        );
        assert_eq!(observed.is_ok(), matching);
    }
}

#[test]
fn discovery_rejects_ambiguous_candidate_and_wrong_binding() {
    let repository = "a".repeat(64);
    let request = "b".repeat(32);
    let mut response = json!({
        "schema":1,"repositoryId":repository,"requestId":request,
        "status":"found","snapshotId":"c".repeat(64)
    });
    let parse = |value: &serde_json::Value| {
        parse_discovery(&repository, &request, &serde_json::to_vec(value).unwrap())
    };
    assert!(parse(&response).unwrap().snapshot_id.is_some());
    response["status"] = json!("ambiguous");
    assert!(parse(&response).is_err());
    response["snapshotId"] = json!(null);
    assert!(parse(&response).unwrap().snapshot_id.is_none());
    response["requestId"] = json!("d".repeat(32));
    assert!(parse(&response).is_err());
}

#[test]
fn destination_ids_are_closed_and_never_share_sockets() {
    let paths = [
        "/run/vision-recovery/runner.sock",
        "/run/vision-recovery-sftp/runner.sock",
        "/run/vision-recovery-s3/runner.sock",
    ];
    for (destination, (id, path)) in Destination::ALL
        .into_iter()
        .zip(["local", "sftp", "s3"].into_iter().zip(paths))
    {
        assert_eq!(json!(destination), id);
        assert_eq!(destination.socket(), Path::new(path));
    }
    assert!(serde_json::from_value::<Destination>(json!("/tmp/runner.sock")).is_err());
    assert!(serde_json::from_value::<Destination>(json!("sftp://host")).is_err());
}
