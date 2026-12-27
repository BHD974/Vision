use super::Operation;
use crate::storage::json_file::JsonFile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::Mutex;

const MAX_ATTEMPTS: usize = 2000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum Outcome {
    Reserved,
    Verified,
    Uncertain,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    operation: Operation,
    outcome: Outcome,
}

struct Ledger {
    file: JsonFile<Vec<Attempt>>,
    lock: Mutex<()>,
}

impl Ledger {
    fn new(path: PathBuf) -> Self {
        Self {
            file: JsonFile::new(path),
            lock: Mutex::new(()),
        }
    }

    async fn reserve(&self, operation: Operation, scopes: &[String]) -> std::io::Result<bool> {
        if !operation.permits_delegation(scopes) {
            return Ok(false);
        }
        let _guard = self.lock.lock().await;
        let mut attempts = self.file.load_or_default().await?;
        if attempts.len() >= MAX_ATTEMPTS
            || attempts.iter().any(|prior| !prior.operation.valid())
            || attempts
                .iter()
                .any(|prior| prior.operation.conflicts_with(&operation))
        {
            return Ok(false);
        }
        attempts.push(Attempt {
            operation,
            outcome: Outcome::Reserved,
        });
        self.file.save(&attempts).await?;
        Ok(true)
    }

    async fn finish(&self, operation: &Operation, outcome: Outcome) -> std::io::Result<bool> {
        if outcome == Outcome::Reserved {
            return Ok(false);
        }
        let _guard = self.lock.lock().await;
        let mut attempts = self.file.load_or_default().await?;
        if attempts.iter().any(|prior| !prior.operation.valid()) {
            return Ok(false);
        }
        let Some(attempt) = attempts
            .iter_mut()
            .find(|item| &item.operation == operation)
        else {
            return Ok(false);
        };
        if attempt.outcome != Outcome::Reserved {
            return Ok(false);
        }
        attempt.outcome = outcome;
        self.file.save(&attempts).await?;
        Ok(true)
    }
}

#[tokio::test]
async fn reservation_survives_restart_and_rejects_duplicate() {
    let dir = std::env::temp_dir().join(format!(
        "vision-operation-ledger-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let path = dir.join("attempts.json");
    let operation = Operation::FilmAdd {
        tmdb_id: 42,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    };
    let scopes = vec!["execute_radarr_add".into()];
    let ledger = Ledger::new(path.clone());
    assert!(!ledger.reserve(operation.clone(), &[]).await.unwrap());
    let (first, second) = tokio::join!(
        ledger.reserve(operation.clone(), &scopes),
        ledger.reserve(operation.clone(), &scopes)
    );
    assert_ne!(first.unwrap(), second.unwrap());
    drop(ledger);
    let restored = Ledger::new(path);
    assert!(!restored.reserve(operation.clone(), &scopes).await.unwrap());
    assert!(restored
        .finish(&operation, Outcome::Uncertain)
        .await
        .unwrap());
    assert!(!restored
        .finish(&operation, Outcome::Verified)
        .await
        .unwrap());
    assert!(!restored.reserve(operation, &scopes).await.unwrap());
    tokio::fs::write(dir.join("attempts.json"), b"{invalid")
        .await
        .unwrap();
    let another = Operation::FilmAdd {
        tmdb_id: 43,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    };
    assert!(restored.reserve(another, &scopes).await.is_err());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
