//! Linux-only descriptor-pinned reads. No HTTP or job entry point.
use super::recovery_member::Member;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
};

pub(super) const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// A bounded local capture. Bytes may be sensitive; do not log or serialize.
pub struct CapturedFile {
    bytes: Vec<u8>,
    digest: [u8; 32],
}

impl CapturedFile {
    /// Returns captured bytes for a future encrypted repository writer.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Returns a digest of the bytes, not an authentication proof.
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
}

pub(super) fn filename(member: Member) -> io::Result<&'static str> {
    Ok(match member {
        Member::Dsm => crate::downloads::download_station::DSM_SETTINGS.filename,
        Member::Truenas => crate::downloads::truenas::SETTINGS.filename,
        Member::Unraid => crate::downloads::unraid::SETTINGS.filename,
        Member::Radarr => "radarr.enc",
        Member::Sonarr => "sonarr.enc",
        Member::Lidarr => "lidarr.enc",
        Member::Prowlarr => "prowlarr.enc",
        Member::Plex => "plex.enc",
        Member::Quven => "quven.enc",
        Member::QuvenMcp => "quven-mcp.enc",
        Member::Jellyfin => "jellyfin.enc",
        Member::Tdarr => "tdarr.enc",
        Member::PersonalIdentity => "personal-identity.json",
        Member::PersonalMemory => "personal-memory.json",
        Member::PersonalPlexIndex => "personal-plex-index.json",
        Member::PersonalQuvenIndex => "personal-quven-index.json",
        Member::PersonalJellyfinIndex => "personal-jellyfin-index.json",
        Member::PersonalPlexMetadata => "personal-plex-metadata.json",
        Member::VerifiedPlaybackDatabase => {
            return Err(invalid("SQLite requires a verified database snapshot"));
        }
    })
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn proc_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn pin(path: &Path, directory: bool) -> io::Result<File> {
    let flags = libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let flags = if directory {
        flags | libc::O_DIRECTORY
    } else {
        flags
    };
    OpenOptions::new().read(true).custom_flags(flags).open(path)
}

pub(super) fn pin_root(root: &Path) -> io::Result<File> {
    if root.as_os_str().is_empty() {
        return Err(invalid("Empty recovery root"));
    }
    let base = if root.is_absolute() { "/" } else { "." };
    let mut directory = pin(Path::new(base), true)?;
    for component in root.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => {
                directory = pin(&proc_path(&directory).join(name), true)?;
            }
            Component::ParentDir | Component::Prefix(_) => {
                return Err(invalid("Invalid recovery root component"));
            }
        }
    }
    Ok(directory)
}

pub(super) fn identity(left: &Metadata, right: &Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn stable(left: &Metadata, right: &Metadata) -> bool {
    identity(left, right)
        && left.is_file()
        && right.is_file()
        && left.nlink() == 1
        && right.nlink() == 1
        && left.len() == right.len()
        && left.mtime() == right.mtime()
        && left.mtime_nsec() == right.mtime_nsec()
        && left.ctime() == right.ctime()
        && left.ctime_nsec() == right.ctime_nsec()
}

/// Captures a closed file member under a server-owned root, without source writes.
///
/// # Errors
/// Rejects unsupported members, unsafe paths, oversized files and detected changes.
/// A caller must separately establish source ownership, locks and job-wide bounds.
pub fn capture_file(root: &Path, member: Member) -> io::Result<CapturedFile> {
    capture_optional(root, member, MAX_FILE_BYTES)?
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

/// Captures a file resolved by its persistence owner, with a tighter size limit.
///
/// # Errors
/// Missing root, invalid path, unsafe member and changes during capture are errors.
pub(super) fn capture_owned(
    path: &Path,
    member: Member,
    limit: u64,
) -> io::Result<Option<CapturedFile>> {
    if path.file_name().and_then(|name| name.to_str()) != Some(filename(member)?) {
        return Err(invalid("Recovery member does not match persistence owner"));
    }
    let root = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    capture_optional(root, member, limit.min(MAX_FILE_BYTES))
}

fn capture_optional(root: &Path, member: Member, limit: u64) -> io::Result<Option<CapturedFile>> {
    let name = filename(member)?;
    let directory = pin_root(root)?;
    capture_pinned(root, &directory, name, limit)
}

fn capture_pinned(
    root: &Path,
    directory: &File,
    name: &str,
    limit: u64,
) -> io::Result<Option<CapturedFile>> {
    let path = proc_path(directory).join(name);
    let pinned = match pin(&path, false) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if !identity(&directory.metadata()?, &pin_root(root)?.metadata()?) {
                return Err(invalid("Recovery root changed"));
            }
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    let before = pinned.metadata()?;
    if !before.is_file() || before.nlink() != 1 || before.len() > limit {
        return Err(invalid("Unsafe or oversized recovery member"));
    }
    // Open the pinned regular inode, not the potentially replaced source name.
    let mut file = File::open(proc_path(&pinned))?;
    if !stable(&before, &file.metadata()?) {
        return Err(invalid("Recovery member changed before reading"));
    }
    let mut bytes = Vec::new();
    let mut bounded = (&mut file).take(limit + 1);
    bounded.read_to_end(&mut bytes)?;
    if bytes.len() as u64 != before.len()
        || !stable(&before, &file.metadata()?)
        || !stable(&before, &pin(&path, false)?.metadata()?)
        || !identity(&directory.metadata()?, &pin_root(root)?.metadata()?)
    {
        return Err(invalid("Recovery member changed during capture"));
    }
    let digest = Sha256::digest(&bytes).into();
    Ok(Some(CapturedFile { bytes, digest }))
}

/// Reads only the fixed recovery job journal, never a caller-provided filename.
pub(super) fn capture_journal(root: &Path) -> io::Result<Option<CapturedFile>> {
    let directory = pin_root(root)?;
    let meta = directory.metadata()?;
    // SAFETY: geteuid has no arguments or memory access.
    let uid = unsafe { libc::geteuid() };
    if meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err(invalid("Unsafe recovery journal root"));
    }
    let name = "recovery-jobs.json";
    let path = proc_path(&directory).join(name);
    match pin(&path, false) {
        Ok(file) => {
            let meta = file.metadata()?;
            if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
                return Err(invalid("Unsafe recovery journal"));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    capture_pinned(root, &directory, name, 2 * 1024 * 1024)
}

/// Reads a closed group from one pinned directory under its owner's lock.
pub(super) fn capture_group(
    root: &Path,
    members: &[Member],
    total_limit: u64,
) -> io::Result<Vec<(Member, Option<CapturedFile>)>> {
    let directory = pin_root(root)?;
    let before = directory.metadata()?;
    let mut remaining = total_limit;
    let mut result = Vec::new();
    for &member in members {
        let limit = remaining.min(MAX_FILE_BYTES);
        let name = filename(member)?;
        let file = capture_pinned(root, &directory, name, limit)?;
        if let Some(file) = &file {
            remaining -= file.bytes().len() as u64;
        }
        result.push((member, file));
    }
    let after = directory.metadata()?;
    if !identity(&before, &after)
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
        || !identity(&after, &pin_root(root)?.metadata()?)
    {
        return Err(invalid("Recovery directory changed during group capture"));
    }
    Ok(result)
}

/// Parses an existing persisted document without accepting ignored fields or defaults.
pub(crate) fn exact_document<T>(bytes: &[u8]) -> io::Result<T>
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let document: T =
        serde_json::from_slice(bytes).map_err(|_| invalid("Invalid recovery document"))?;
    let original: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("Invalid recovery document"))?;
    let canonical =
        serde_json::to_value(&document).map_err(|_| invalid("Invalid recovery document"))?;
    if canonical != original {
        return Err(invalid("Unsupported recovery document shape"));
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    use std::{
        fs,
        os::unix::{fs::symlink, net::UnixListener},
    };

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let mut random = [0u8; 16];
            OsRng.fill_bytes(&mut random);
            let dir = std::env::temp_dir().join(format!(
                "vision-recovery-{:032x}",
                u128::from_le_bytes(random)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn captures_exact_bytes_without_source_mutation() {
        let fixture = Fixture::new();
        let path = fixture.0.join("radarr.enc");
        fs::write(&path, b"abc").unwrap();
        let original = fs::metadata(&path).unwrap();
        let captured = capture_file(&fixture.0, Member::Radarr).unwrap();
        assert_eq!(captured.bytes(), b"abc");
        assert_eq!(
            crate::security::crypto::lower_hex(&captured.digest()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(stable(&original, &fs::metadata(&path).unwrap()));
        assert_eq!(fs::read(path).unwrap(), b"abc");
    }

    #[test]
    fn rejects_symlinks_hardlinks_and_special_files() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        let path = root.join("radarr.enc");
        let target = root.join("unselected.enc");
        fs::write(&target, b"unselected").unwrap();
        symlink(&target, &path).unwrap();
        assert!(capture_file(root, Member::Radarr).is_err());
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        assert!(capture_file(root, Member::Radarr).is_err());
        fs::remove_file(&path).unwrap();
        let socket = UnixListener::bind(&path).unwrap();
        assert!(capture_file(root, Member::Radarr).is_err());
        drop(socket);
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(capture_file(root, Member::Radarr).is_err());
        let alias = root.join("alias");
        symlink(root, &alias).unwrap();
        assert!(capture_file(&alias, Member::Radarr).is_err());
        assert!(capture_file(&root.join(".."), Member::Radarr).is_err());
    }

    #[test]
    fn missing_oversized_and_database_members_fail_closed() {
        let fixture = Fixture::new();
        assert_eq!(
            capture_file(&fixture.0, Member::Radarr)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::NotFound
        );
        File::create(fixture.0.join("radarr.enc"))
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert!(capture_file(&fixture.0, Member::Radarr).is_err());
        assert!(capture_file(&fixture.0, Member::VerifiedPlaybackDatabase).is_err());
    }

    #[test]
    fn replacement_is_distinguished_from_pinned_inode() {
        let fixture = Fixture::new();
        let path = fixture.0.join("radarr.enc");
        fs::write(&path, b"old").unwrap();
        let pinned = pin(&path, false).unwrap();
        let replacement = fixture.0.join("replacement");
        fs::write(&replacement, b"new").unwrap();
        fs::rename(replacement, &path).unwrap();
        assert!(!stable(
            &pinned.metadata().unwrap(),
            &fs::metadata(&path).unwrap()
        ));
        assert_eq!(fs::read(proc_path(&pinned)).unwrap(), b"old");
    }
}
