//! Durable bounded duplicate admission for public advisory calls.
use super::*;
use crate::{security::crypto, storage::json_file::JsonFile};
use tokio::io::AsyncReadExt;

const PURPOSE: &[u8] = b"agent-admission-v1";
pub(super) const WINDOW_SECONDS: u64 = 24 * 60 * 60;
const MAX_ENTRIES: usize = 4096;
const MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    fingerprint: String,
    reserved_at: u64,
}

fn valid_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn valid_request_id(value: &str) -> bool {
    valid_hex(value, 32)
}

async fn load(path: &std::path::Path, token: &str) -> Result<Vec<Entry>, ApiError> {
    let file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(unavailable()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| unavailable())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(unavailable());
    }
    let entries =
        crypto::decrypt_typed::<Vec<Entry>>(&bytes, token, PURPOSE).ok_or_else(unavailable)?;
    let mut seen = std::collections::HashSet::new();
    if entries.len() > MAX_ENTRIES
        || entries
            .iter()
            .any(|entry| !valid_hex(&entry.fingerprint, 64) || !seen.insert(&entry.fingerprint))
    {
        return Err(unavailable());
    }
    Ok(entries)
}

/// Reserve before any inference. Caller holds the common inference slot.
/// Fail closed on corruption or capacity; no unexpired entry is evicted.
pub(super) async fn reserve(
    path: &std::path::Path,
    token: &str,
    fingerprint: &str,
    now: u64,
) -> Result<(), ApiError> {
    if !valid_hex(fingerprint, 64) {
        return Err(unavailable());
    }
    let mut entries = load(path, token).await?;
    entries.retain(|entry| now.saturating_sub(entry.reserved_at) < WINDOW_SECONDS);
    if entries.iter().any(|entry| entry.fingerprint == fingerprint) {
        return Err(error(
            StatusCode::CONFLICT,
            "Conseil déjà réservé : ne pas relancer automatiquement",
        ));
    }
    if entries.len() >= MAX_ENTRIES {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Capacité des réservations de conseil atteinte",
        ));
    }
    entries.push(Entry {
        fingerprint: fingerprint.to_owned(),
        reserved_at: now,
    });
    let encrypted = crypto::encrypt_typed(&entries, token, PURPOSE).map_err(|_| unavailable())?;
    if encrypted.len() as u64 > MAX_FILE_BYTES {
        return Err(unavailable());
    }
    JsonFile::<()>::new(path.to_path_buf())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reservation_survives_reload_and_refuses_corruption() {
        let dir = std::env::temp_dir().join(format!(
            "vision-agent-admission-{}-{}",
            std::process::id(),
            crate::security::session::now()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("agent-admission.enc");
        let token = "test-admission-token-at-least-32-characters";
        let fingerprint = "a".repeat(64);
        assert!(valid_request_id(&"b".repeat(32)));
        assert!(!valid_request_id(&"B".repeat(32)));
        assert!(!valid_request_id("private text"));
        reserve(&path, token, &fingerprint, 100).await.unwrap();
        let bytes = tokio::fs::read(&path).await.unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(&fingerprint));
        assert!(reserve(&path, token, &fingerprint, 101).await.is_err());
        assert!(reserve(&path, token, &fingerprint, 99).await.is_err());
        assert!(reserve(&path, "wrong", &"b".repeat(64), 101).await.is_err());
        reserve(&path, token, &fingerprint, 100 + WINDOW_SECONDS)
            .await
            .unwrap();
        tokio::fs::write(&path, b"corrupt").await.unwrap();
        assert!(reserve(&path, token, &"b".repeat(64), 102).await.is_err());
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"corrupt");
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn full_ledger_preserves_every_unexpired_reservation() {
        let dir = std::env::temp_dir().join(format!(
            "vision-agent-admission-capacity-{}-{}",
            std::process::id(),
            crate::security::session::now()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("agent-admission.enc");
        let token = "test-admission-token-at-least-32-characters";
        let entries: Vec<_> = (0..MAX_ENTRIES)
            .map(|index| Entry {
                fingerprint: format!("{index:064x}"),
                reserved_at: 100,
            })
            .collect();
        let bytes = crypto::encrypt_typed(&entries, token, PURPOSE).unwrap();
        tokio::fs::write(&path, &bytes).await.unwrap();
        assert!(reserve(&path, token, &"f".repeat(64), 101).await.is_err());
        assert_eq!(tokio::fs::read(&path).await.unwrap(), bytes);
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
