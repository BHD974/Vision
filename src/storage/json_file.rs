use aes_gcm::aead::{rand_core::RngCore, OsRng};
use serde::{de::DeserializeOwned, Serialize};
use std::{marker::PhantomData, path::PathBuf};
use tokio::io::AsyncWriteExt;

/// Stores typed JSON through a synchronized temporary file and an atomic rename.
pub(crate) struct JsonFile<T> {
    path: PathBuf,
    marker: PhantomData<T>,
}

impl<T> JsonFile<T> {
    /// Binds a JSON document to its destination path.
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            marker: PhantomData,
        }
    }

    /// Loads a document, using the default only if no file exists.
    pub(crate) async fn load_or_default(&self) -> std::io::Result<T>
    where
        T: DeserializeOwned + Default,
    {
        match tokio::fs::read(&self.path).await {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(err) => Err(err),
        }
    }

    /// Persists arbitrary bytes using the same atomic replacement procedure.
    pub(crate) async fn save_bytes(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let temp = self.path.with_extension(format!(
            "{}.{:032x}.tmp",
            std::process::id(),
            u128::from_le_bytes(random)
        ));
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&temp).await?;
        let result = async {
            file.write_all(bytes).await?;
            file.sync_all().await?;
            drop(file);
            commit_file(&temp, &self.path)
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(&temp).await;
        }
        result
    }

    /// Persists a value without exposing a partially written destination.
    /// Callers must hold the corresponding document's update lock.
    pub(crate) async fn save(&self, value: &T) -> std::io::Result<()>
    where
        T: Serialize,
    {
        let bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
        self.save_bytes(&bytes).await
    }
}

// Once the temporary data is synchronized, finish the local commit without an
// async cancellation point that could release the caller's document lock.
fn commit_file(temp: &std::path::Path, path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let directory = std::fs::File::open(
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new(".")),
    )?;
    std::fs::rename(temp, path)?;
    #[cfg(unix)]
    directory.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::JsonFile;

    #[tokio::test]
    async fn json_file_missing_defaults_but_corrupt_data_is_rejected() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-json-invalid-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("settings.json");
        let file = JsonFile::<Vec<String>>::new(path.clone());
        assert!(file.load_or_default().await.unwrap().is_empty());
        tokio::fs::write(&path, b"{invalid").await.unwrap();
        assert_eq!(
            file.load_or_default().await.unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn orphaned_legacy_temp_does_not_block_secure_save() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-orphan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("sonarr.enc");
        let orphan = path.with_extension("tmp");
        tokio::fs::write(&orphan, b"old-interrupted-save")
            .await
            .unwrap();
        let file = JsonFile::<()>::new(path.clone());
        file.save_bytes(b"new-encrypted-settings").await.unwrap();
        assert_eq!(
            tokio::fs::read(&path).await.unwrap(),
            b"new-encrypted-settings"
        );
        assert_eq!(
            tokio::fs::read(&orphan).await.unwrap(),
            b"old-interrupted-save"
        );
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn replacing_permissive_settings_restores_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "vision-private-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("gateway.json");
        tokio::fs::write(&path, b"old-settings").await.unwrap();
        tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .await
            .unwrap();
        JsonFile::<()>::new(path.clone())
            .save_bytes(b"new-settings")
            .await
            .unwrap();
        let permissions = tokio::fs::metadata(&path).await.unwrap().permissions();
        assert_eq!(permissions.mode() & 0o777, 0o600);
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"new-settings");
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn raw_bytes_are_saved_atomically_without_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-bytes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("encrypted.enc");
        let file = JsonFile::<()>::new(path.clone());
        file.save_bytes(b"first").await.unwrap();
        file.save_bytes(b"second").await.unwrap();
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"second");
        assert!(!path.with_extension("tmp").exists());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn json_file_round_trip_and_no_leftover_temp() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-json-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("test.json");
        let value = serde_json::json!({"groups":[["AV1","HDR10+"]]});
        JsonFile::new(path.clone()).save(&value).await.unwrap();
        let restored: serde_json::Value =
            serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
        assert_eq!(restored, value);
        assert!(!path.with_extension("tmp").exists());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
