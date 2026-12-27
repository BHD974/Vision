//! Owner-controlled SQLite path checks and verified Global Playback capture.
use super::{
    recovery_capture::{identity, pin_root},
    recovery_sqlite::{capture_checked, SqliteCapture},
};
use crate::{models::Config, plex::global::recovery};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::Duration,
};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn trusted(metadata: &Metadata, owner: u32) -> bool {
    metadata.uid() == owner && metadata.mode() & 0o022 == 0
}

fn member(path: &Path, owner: u32) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.nlink() == 1 && trusted(&meta, owner) => Ok(Some(meta)),
        Ok(_) => Err(invalid("Unsafe playback file")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn sidecars(path: &Path, owner: u32) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push("-journal");
    if member(Path::new(&name), owner)?.is_some() {
        return Err(invalid("Unexpected playback rollback journal"));
    }
    for suffix in ["-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        member(Path::new(&name), owner)?;
    }
    Ok(())
}

fn validate_schedule(path: &Path, root: &Path) -> io::Result<()> {
    // SAFETY: geteuid has no arguments or memory access.
    let owner = unsafe { libc::geteuid() };
    let directory = pin_root(root)?;
    if !trusted(&directory.metadata()?, owner)
        || path.parent().unwrap_or_else(|| Path::new(".")) != root
        || member(path, owner)?.is_none()
    {
        return Err(invalid("Unsafe playback schedule"));
    }
    Ok(())
}

fn capture_path(path: &Path, cancelled: &AtomicBool) -> io::Result<SqliteCapture> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let root = absolute
        .parent()
        .ok_or_else(|| invalid("Missing playback root"))?;
    let directory = pin_root(root)?;
    let before = directory.metadata()?;
    // The SQLite VFS opens WAL sidecars by pathname. Restrict its directory
    // and ancestors to trusted writers, and reject links before opening.
    // SAFETY: geteuid has no arguments or memory access.
    let owner = unsafe { libc::geteuid() };
    if !trusted(&before, owner) {
        return Err(invalid("Playback root must be owner controlled"));
    }
    for ancestor in root.ancestors().skip(1) {
        let meta = fs::symlink_metadata(ancestor)?;
        let sticky = meta.mode() & 0o1000 != 0;
        if !meta.is_dir()
            || (meta.uid() != 0 && meta.uid() != owner)
            || (meta.mode() & 0o022 != 0 && !sticky)
        {
            return Err(invalid("Untrusted playback ancestor"));
        }
    }
    let source =
        member(&absolute, owner)?.ok_or_else(|| invalid("Verified playback database missing"))?;
    sidecars(&absolute, owner)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut db = Connection::open_with_flags(&absolute, flags)
        .map_err(|_| invalid("Playback database unavailable"))?;
    db.busy_timeout(Duration::from_millis(250))
        .map_err(|_| invalid("Playback busy timeout unavailable"))?;
    db.pragma_update(None, "trusted_schema", false)
        .map_err(|_| invalid("Playback schema policy unavailable"))?;
    db.pragma_update(None, "query_only", true)
        .map_err(|_| invalid("Playback read-only policy unavailable"))?;
    let capture = capture_checked(&mut db, cancelled, recovery::validate_database)?;
    let after =
        member(&absolute, owner)?.ok_or_else(|| invalid("Playback database disappeared"))?;
    if !identity(&source, &after) || !identity(&before, &pin_root(root)?.metadata()?) {
        return Err(invalid("Playback source changed"));
    }
    sidecars(&absolute, owner)?;
    Ok(capture)
}

/// Captures only the database matching a fresh Plex identity and durable binding.
///
/// # Errors
/// Unconfigured, unverified, missing, unsafe, oversized or inconsistent sources
/// fail closed. No archive or restore is performed. Network verification occurs
/// before locking the local scheduler; the blocking task owns that lock.
pub async fn capture_playback(
    c: &Arc<Config>,
    cancelled: Arc<AtomicBool>,
) -> io::Result<SqliteCapture> {
    let binding = recovery::Binding::verify(c).await?;
    let c = c.clone();
    tokio::task::spawn_blocking(move || {
        let _guard = c.gateway.playback_schedule.blocking_lock();
        let handle = tokio::runtime::Handle::current();
        let schedule = c.plex_file.with_file_name("plex-global-schedule.json");
        validate_schedule(&schedule, c.gateway.personal_recovery_root())?;
        let path: PathBuf = handle.block_on(binding.current_path(&c))?;
        let capture = capture_path(&path, &cancelled)?;
        validate_schedule(&schedule, c.gateway.personal_recovery_root())?;
        if handle.block_on(binding.current_path(&c))? != path {
            return Err(invalid("Playback binding changed"));
        }
        Ok(capture)
    })
    .await
    .map_err(|_| invalid("Playback capture interrupted"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn rejects_symlinks_hardlinks_and_unsafe_sidecars() {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let root = std::env::temp_dir().join(format!(
            "vision-playback-path-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("playback.sqlite");
        let target = root.join("other.sqlite");
        fs::write(&target, b"fixture").unwrap();
        let cancelled = AtomicBool::new(false);
        symlink(&target, &path).unwrap();
        assert!(capture_path(&path, &cancelled).is_err());
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        assert!(capture_path(&path, &cancelled).is_err());
        fs::remove_file(&path).unwrap();
        fs::rename(&target, &path).unwrap();
        let wal = root.join("playback.sqlite-wal");
        symlink(&path, &wal).unwrap();
        assert!(capture_path(&path, &cancelled).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
