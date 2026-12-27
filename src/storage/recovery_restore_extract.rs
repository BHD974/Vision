//! Anonymous, sealed extraction files. No directory or live restore target.
use super::{admission::check_deadline, check, invalid, Member, ValidatedPackage};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    os::fd::{AsRawFd, FromRawFd},
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

const CHUNK_BYTES: usize = 64 * 1024;
const SEALS: libc::c_int =
    libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;

/// Redacted evidence of an isolated extraction; no contents, paths or keys.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionEvidence {
    members: Vec<Member>,
    bytes: usize,
    unverified_history_connections: Vec<Member>,
    playback_validated: bool,
    isolated_readback_verified: bool,
    live_restore_allowed: bool,
}

fn anonymous_file() -> io::Result<File> {
    // SAFETY: constant NUL-terminated name, no path resolution; successful
    // descriptor is uniquely owned and closed by File on every exit.
    let fd = unsafe {
        libc::memfd_create(
            c"vision-recovery-extraction".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd was created above and has not been transferred.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn seal(file: &File) -> io::Result<()> {
    // SAFETY: valid descriptor; these fcntl operations take integer arguments.
    let result = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, SEALS) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: valid descriptor; F_GET_SEALS takes no third argument.
    let observed = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) };
    if observed < 0 || observed & SEALS != SEALS {
        return Err(invalid("Recovery extraction seal mismatch"));
    }
    Ok(())
}

fn reserve(file: &File, bytes: usize) -> io::Result<()> {
    // SAFETY: valid descriptor; length is bounded by the validated member size.
    let result = unsafe { libc::fallocate(file.as_raw_fd(), 0, 0, bytes as libc::off_t) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Reserve,
    Write,
    Read,
}

fn extract_member(
    bytes: &[u8],
    expected_sha256: &str,
    cancelled: &AtomicBool,
    deadline: Instant,
    mut before: impl FnMut(Stage) -> io::Result<()>,
) -> io::Result<File> {
    check_deadline(cancelled, deadline)?;
    let mut file = anonymous_file()?;
    before(Stage::Reserve)?;
    reserve(&file, bytes.len())?;
    for chunk in bytes.chunks(CHUNK_BYTES) {
        before(Stage::Write)?;
        check_deadline(cancelled, deadline)?;
        file.write_all(chunk)?;
    }
    seal(&file)?;
    if file.metadata()?.len() != bytes.len() as u64 {
        return Err(invalid("Recovery extraction size mismatch"));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut buffer = [0_u8; CHUNK_BYTES];
    let mut digest = Sha256::new();
    for chunk in bytes.chunks(CHUNK_BYTES) {
        before(Stage::Read)?;
        check_deadline(cancelled, deadline)?;
        let part = &mut buffer[..chunk.len()];
        file.read_exact(part)?;
        if part != chunk {
            return Err(invalid("Recovery extraction bytes differ"));
        }
        digest.update(part);
    }
    if file.read(&mut buffer[..1])? != 0 {
        return Err(invalid("Unexpected recovery extraction data"));
    }
    let digest: [u8; 32] = digest.finalize().into();
    if crate::security::crypto::lower_hex(&digest) != expected_sha256 {
        return Err(invalid("Recovery extraction digest mismatch"));
    }
    check_deadline(cancelled, deadline)?;
    Ok(file)
}

pub(super) fn run(
    package: &ValidatedPackage,
    deployment_key: Option<&str>,
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
) -> io::Result<ExtractionEvidence> {
    check_deadline(&cancelled, deadline)?;
    let unverified_history_connections = package.validate_history(deployment_key, &cancelled)?;
    check_deadline(&cancelled, deadline)?;
    let playback_validated = package.validate_playback(cancelled.clone())?;
    check_deadline(&cancelled, deadline)?;
    let mut members = Vec::new();
    let mut total = 0_usize;
    // One file at a time: only redacted evidence survives; no reusable handle
    // or plaintext path can be obtained from the result.
    for record in &package.manifest.members {
        check(&cancelled)?;
        let Some(bytes) = package.payload(record.member) else {
            continue;
        };
        let expected = record
            .sha256
            .as_deref()
            .ok_or_else(|| invalid("Recovery extraction digest missing"))?;
        let file = extract_member(bytes, expected, &cancelled, deadline, |_| Ok(()))?;
        drop(file);
        total += bytes.len();
        members.push(record.member);
    }
    check_deadline(&cancelled, deadline)?;
    Ok(ExtractionEvidence {
        members,
        bytes: total,
        unverified_history_connections,
        playback_validated,
        isolated_readback_verified: true,
        live_restore_allowed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymous_readback_is_sealed_and_refuses_invalid_digest_or_cancellation() {
        let bytes = b"synthetic extraction fixture";
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let digest = crate::security::crypto::lower_hex(&digest);
        let active = AtomicBool::new(false);
        let deadline = super::super::admission::deadline();
        let mut file = extract_member(bytes, &digest, &active, deadline, |_| Ok(())).unwrap();
        assert!(file.write_all(b"mutation").is_err());
        assert!(file.set_len(0).is_err());
        assert_eq!(file.metadata().unwrap().len(), bytes.len() as u64);
        assert!(extract_member(bytes, &"0".repeat(64), &active, deadline, |_| Ok(())).is_err());
        let cancelled = AtomicBool::new(true);
        assert!(extract_member(bytes, &digest, &cancelled, deadline, |_| Ok(())).is_err());
    }

    #[test]
    fn refuses_reservation_failure_and_midstream_interruption() {
        use std::sync::atomic::Ordering;

        let bytes = vec![42_u8; CHUNK_BYTES * 3];
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        let digest = crate::security::crypto::lower_hex(&digest);
        let active = AtomicBool::new(false);
        let deadline = super::super::admission::deadline();
        let result = extract_member(&bytes, &digest, &active, deadline, |stage| {
            assert!(stage == Stage::Reserve);
            Err(io::Error::from_raw_os_error(libc::ENOSPC))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::ENOSPC));
        for stop in [Stage::Write, Stage::Read] {
            let cancelled = AtomicBool::new(false);
            let mut chunks = 0;
            let result = extract_member(&bytes, &digest, &cancelled, deadline, |stage| {
                if stage == stop {
                    chunks += 1;
                    if chunks == 2 {
                        cancelled.store(true, Ordering::Release);
                    }
                }
                Ok(())
            });
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
            assert_eq!(chunks, 2);
        }
        let expired = extract_member(&bytes, &digest, &active, Instant::now(), |_| Ok(()));
        assert_eq!(expired.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(extract_member(&bytes, &digest, &active, deadline, |_| Ok(())).is_ok());
    }
}
