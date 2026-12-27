use super::*;
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let root = std::env::temp_dir().join(format!(
            "vision-recovery-jobs-{:032x}",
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
async fn durable_dispatch_boundary_and_interruption_fail_closed() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let id = "a".repeat(32);
    let mut journal = Journal::load(&c).await.unwrap();
    journal.jobs.push(Job::new(
        id.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    journal.save(&c).await.unwrap();
    let mut restarted = Journal::load(&c).await.unwrap();
    assert!(restarted.interrupted());
    assert!(!restarted.blocked());
    assert_eq!(json!(restarted.find(&id).unwrap())["phase"], "failed");
    restarted.save(&c).await.unwrap();
    let second = "b".repeat(32);
    restarted.jobs.push(Job::new(
        second.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    restarted
        .begin_transfer(&second, "c".repeat(64), 100, "f".repeat(64))
        .unwrap();
    restarted.save(&c).await.unwrap();
    let new_process = crate::router_tests::test_state(&fixture.0);
    let mut restarted = Journal::load(&new_process).await.unwrap();
    assert!(restarted.interrupted());
    assert!(restarted.blocked());
    let record = json!(restarted.find(&second).unwrap());
    assert_eq!(record["destination"], "local");
    assert_eq!(record["dispatch"]["sha256"], "c".repeat(64));
    assert_eq!(record["dispatch"]["bytes"], 100);
    assert_eq!(record["dispatch"]["repositoryId"], "f".repeat(64));
    assert_eq!(
        json!(restarted.find(&second).unwrap())["phase"],
        "uncertain"
    );
    assert!(restarted
        .transition(&second, Phase::Uncertain, Phase::Transferring, None)
        .is_err());
    restarted.save(&new_process).await.unwrap();
    assert!(Journal::load(&new_process).await.unwrap().blocked());
}

#[tokio::test]
async fn invalid_or_duplicate_journal_never_opens_execution() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let mut journal = Journal::default();
    let job = Job::new(
        "a".repeat(32),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    );
    journal.jobs.push(job.clone());
    journal.jobs.push(job);
    assert!(journal.save(&c).await.is_err());
    fs::write(fixture.0.join("recovery-jobs.json"), b"broken").unwrap();
    assert!(Journal::load(&c).await.is_err());
    assert!(!c.gateway.recovery.enabled());
}

#[test]
fn dispatch_requires_valid_evidence_and_rejects_mismatched_receipt() {
    let id = "a".repeat(32);
    let mut journal = Journal::default();
    journal.jobs.push(Job::new(
        id.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    assert!(journal
        .begin_transfer(&id, "bad".into(), 100, "f".repeat(64))
        .is_err());
    assert!(journal
        .begin_transfer(&id, "c".repeat(64), 0, "f".repeat(64))
        .is_err());
    journal
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .unwrap();
    assert!(journal
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .is_err());
    let receipt = |digest: String, repository_id: String| {
        serde_json::from_value::<Receipt>(json!({
            "schema":1,"snapshotId":"d".repeat(64),"sha256":digest,
            "bytes":100,"readbackVerified":true,"repositoryId":repository_id
        }))
        .unwrap()
    };
    assert!(journal
        .transition(
            &id,
            Phase::Transferring,
            Phase::Verified,
            Some(receipt("e".repeat(64), "f".repeat(64)))
        )
        .is_err());
    assert!(journal
        .transition(
            &id,
            Phase::Transferring,
            Phase::Verified,
            Some(receipt("c".repeat(64), "a".repeat(64)))
        )
        .is_err());
    assert_eq!(json!(journal.find(&id).unwrap())["phase"], "transferring");
    journal
        .transition(
            &id,
            Phase::Transferring,
            Phase::Verified,
            Some(receipt("c".repeat(64), "f".repeat(64))),
        )
        .unwrap();
    assert_eq!(json!(journal.find(&id).unwrap())["phase"], "verified");
}

#[tokio::test]
async fn legacy_uncertain_record_stays_blocking_without_invented_evidence() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let legacy: Journal = serde_json::from_value(json!({
        "schema":1,"jobs":[{"id":"a".repeat(32),"sources":["personalMemory"],
        "phase":"uncertain","createdAt":1,"updatedAt":2,"receipt":null}]
    }))
    .unwrap();
    legacy.save(&c).await.unwrap();
    let loaded = Journal::load(&c).await.unwrap();
    assert!(loaded.blocked());
    let record = json!(loaded.find(&"a".repeat(32)).unwrap());
    assert!(record["dispatch"].is_null());
    assert!(record["destination"].is_null());
}

#[tokio::test]
async fn uncertain_dispatch_requires_matching_snapshot_evidence() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let id = "a".repeat(32);
    let mut journal = Journal::default();
    journal.jobs.push(Job::new(
        id.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    assert!(journal
        .find(&id)
        .unwrap()
        .reconciliation_binding()
        .is_none());
    journal
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .unwrap();
    journal.interrupted();
    journal.save(&c).await.unwrap();
    let mut journal = Journal::load(&c).await.unwrap();
    let binding = journal.find(&id).unwrap().reconciliation_binding().unwrap();
    assert_eq!(
        binding,
        ("f".repeat(64).as_str(), "c".repeat(64).as_str(), 100)
    );
    assert!(journal
        .transition(&id, Phase::Uncertain, Phase::Verified, None)
        .is_err());
    let receipt = serde_json::from_value::<Receipt>(json!({
        "schema":1,"snapshotId":"d".repeat(64),"sha256":"c".repeat(64),
        "bytes":100,"readbackVerified":true,"repositoryId":"f".repeat(64)
    }))
    .unwrap();
    journal
        .transition(&id, Phase::Uncertain, Phase::Verified, Some(receipt))
        .unwrap();
    journal.save(&c).await.unwrap();
    let restarted = Journal::load(&c).await.unwrap();
    assert!(!restarted.blocked());
    assert_eq!(json!(restarted.find(&id).unwrap())["phase"], "verified");
}

#[tokio::test]
async fn administrative_closure_preserves_dispatch_and_never_claims_success() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let id = "a".repeat(32);
    let mut journal = Journal::default();
    journal.jobs.push(Job::new(
        id.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    assert!(journal.close(&id, CloseReason::OperatorAbandoned).is_err());
    journal
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .unwrap();
    journal.interrupted();
    let previous = json!(journal.find(&id).unwrap());
    journal
        .close(&id, CloseReason::RepositoryUnavailable)
        .unwrap();
    let closed = json!(journal.find(&id).unwrap());
    assert_eq!(closed["phase"], "closedUnverified");
    assert_eq!(closed["dispatch"], previous["dispatch"]);
    assert_eq!(closed["closure"]["reason"], "repositoryUnavailable");
    assert_eq!(closed["closure"]["closedBy"], "registeredAdministrator");
    assert!(closed["receipt"].is_null());
    assert!(!journal.blocked());
    journal
        .close(&id, CloseReason::RepositoryUnavailable)
        .unwrap();
    assert_eq!(json!(journal.find(&id).unwrap()), closed);
    assert!(journal.close(&id, CloseReason::EvidenceMismatch).is_err());
    journal.save(&c).await.unwrap();
    let mut restarted = Journal::load(&c).await.unwrap();
    assert_eq!(json!(restarted.find(&id).unwrap()), closed);
    assert!(!restarted.interrupted());
    assert!(restarted
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .is_err());
}

#[tokio::test]
async fn journal_capacity_preserves_all_request_ids_and_fails_closed() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let mut journal = Journal::default();
    for index in 0..MAX_JOBS {
        let id = format!("{index:032x}");
        journal.jobs.push(Job::new(
            id.clone(),
            vec![Source::PersonalMemory],
            Destination::Local,
            None,
        ));
        journal
            .transition(&id, Phase::Accepted, Phase::Failed, None)
            .unwrap();
    }
    assert!(journal.full());
    journal.save(&c).await.unwrap();
    let mut restarted = Journal::load(&c).await.unwrap();
    assert!(restarted.full());
    assert!(restarted.find(&format!("{:032x}", 0)).is_some());
    restarted.jobs.push(Job::new(
        format!("{MAX_JOBS:032x}"),
        vec![Source::PersonalMemory],
        Destination::Local,
        None,
    ));
    assert!(restarted.save(&c).await.is_err());
    assert_eq!(Journal::load(&c).await.unwrap().jobs.len(), MAX_JOBS);
}

#[tokio::test]
async fn expected_repository_is_persistent_and_rejects_mismatch_before_dispatch() {
    let fixture = Fixture::new();
    let c = crate::router_tests::test_state(&fixture.0);
    let id = "a".repeat(32);
    let mut journal = Journal::default();
    journal.jobs.push(Job::new(
        id.clone(),
        vec![Source::PersonalMemory],
        Destination::Local,
        Some("f".repeat(64)),
    ));
    journal.save(&c).await.unwrap();
    let mut journal = Journal::load(&c).await.unwrap();
    assert!(journal
        .begin_transfer(&id, "c".repeat(64), 100, "e".repeat(64))
        .is_err());
    let record = json!(journal.find(&id).unwrap());
    assert_eq!(record["phase"], "accepted");
    assert_eq!(record["expectedRepositoryId"], "f".repeat(64));
    assert!(record["dispatch"].is_null());
    journal
        .begin_transfer(&id, "c".repeat(64), 100, "f".repeat(64))
        .unwrap();
    journal.save(&c).await.unwrap();
    let mut tampered = json!(journal);
    tampered["jobs"][0]["expectedRepositoryId"] = json!("e".repeat(64));
    let tampered: Journal = serde_json::from_value(tampered).unwrap();
    assert!(tampered.save(&c).await.is_err());
}
