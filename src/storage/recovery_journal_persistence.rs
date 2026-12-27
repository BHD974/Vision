//! Durable, bounded recovery journal persistence.
use super::{invalid, Journal, JOURNAL};
use crate::{
    models::Shared,
    storage::{json_file::JsonFile, recovery_capture::capture_journal},
};
use std::io;

impl Journal {
    pub(in crate::storage::recovery_jobs) async fn load(c: &Shared) -> io::Result<Self> {
        let root = c.gateway.personal_recovery_root().to_owned();
        let data = tokio::task::spawn_blocking(move || capture_journal(&root))
            .await
            .map_err(|_| invalid())??;
        let journal: Self = match data {
            Some(data) => serde_json::from_slice(data.bytes()).map_err(|_| invalid())?,
            None => Self::default(),
        };
        if !journal.valid() {
            return Err(invalid());
        }
        Ok(journal)
    }

    pub(in crate::storage::recovery_jobs) async fn save(&self, c: &Shared) -> io::Result<()> {
        if !self.valid() {
            return Err(invalid());
        }
        JsonFile::new(c.gateway.personal_recovery_root().join(JOURNAL))
            .save(self)
            .await
    }
}
