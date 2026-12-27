//! Conservative resource admission for one isolated recovery drill.
use super::{
    check, extract, invalid, validate_restore_package, ExtractionEvidence, MAX_PACKAGE_BYTES,
};
use std::{
    io,
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

const BASE_RESERVE_BYTES: usize = 64 * 1024 * 1024;
const PACKAGE_MEMORY_FACTOR: usize = 16;
const DRILL_TIMEOUT: Duration = Duration::from_secs(30);

/// An admitted exact package length and estimated working-memory reserve.
/// This is not a reservation of physical RAM; deployment limits still apply.
pub struct RestoreAdmission {
    bytes: usize,
    estimated_bytes: usize,
}

pub(super) fn deadline() -> Instant {
    Instant::now() + DRILL_TIMEOUT
}

pub(super) fn check_deadline(cancelled: &AtomicBool, deadline: Instant) -> io::Result<()> {
    check(cancelled)?;
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}

/// Rejects packages exceeding the server-provided available working budget.
/// Call before retrieving a journal-bound package. The conservative estimate
/// covers encoded/decoded data, owner JSON, SQLite copy and one memfd, but is
/// not a hard allocator or cgroup guarantee. Never use a browser-supplied budget.
///
/// # Errors
/// Invalid size, overflow or insufficient working budget.
pub fn admit_isolated_restore(
    package_bytes: usize,
    available_budget_bytes: usize,
) -> io::Result<RestoreAdmission> {
    if !(1..=MAX_PACKAGE_BYTES).contains(&package_bytes) {
        return Err(invalid("Invalid recovery drill size"));
    }
    let estimated_bytes = package_bytes
        .checked_mul(PACKAGE_MEMORY_FACTOR)
        .and_then(|bytes| bytes.checked_add(BASE_RESERVE_BYTES))
        .ok_or_else(|| invalid("Recovery drill memory estimate overflow"))?;
    if estimated_bytes > available_budget_bytes {
        return Err(io::Error::new(
            io::ErrorKind::OutOfMemory,
            "Insufficient recovery drill working budget",
        ));
    }
    Ok(RestoreAdmission {
        bytes: package_bytes,
        estimated_bytes,
    })
}

impl RestoreAdmission {
    /// Estimated working reserve in bytes, not measured memory usage.
    pub fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }

    /// Validates and extracts the exact admitted readback. The caller must
    /// retain the exclusive recovery slot until this call returns.
    ///
    /// # Errors
    /// Refuses size mismatch, failed integrity/owner checks, cancellation,
    /// expired cooperative deadline or extraction failure.
    pub fn validate_and_extract(
        self,
        bytes: &[u8],
        expected_digest: &[u8; 32],
        deployment_key: Option<&str>,
        cancelled: Arc<AtomicBool>,
    ) -> io::Result<ExtractionEvidence> {
        self.validate_bound(bytes, expected_digest, None, deployment_key, cancelled)
    }

    /// Also requires the original durable source selection.
    pub fn validate_bound(
        self,
        bytes: &[u8],
        expected_digest: &[u8; 32],
        sources: Option<&[super::Source]>,
        deployment_key: Option<&str>,
        cancelled: Arc<AtomicBool>,
    ) -> io::Result<ExtractionEvidence> {
        let deadline = deadline();
        check_deadline(&cancelled, deadline)?;
        if bytes.len() != self.bytes {
            return Err(invalid("Recovery drill admitted size mismatch"));
        }
        let package = validate_restore_package(bytes, expected_digest, &cancelled)?;
        if sources.is_some_and(|sources| package.sources() != sources) {
            return Err(invalid("Recovery drill source selection mismatch"));
        }
        check_deadline(&cancelled, deadline)?;
        extract::run(&package, deployment_key, cancelled, deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_rejects_insufficient_budget_and_unbound_length() {
        let estimate = BASE_RESERVE_BYTES + PACKAGE_MEMORY_FACTOR * 128;
        assert!(admit_isolated_restore(0, usize::MAX).is_err());
        assert!(admit_isolated_restore(MAX_PACKAGE_BYTES + 1, usize::MAX).is_err());
        let error = admit_isolated_restore(128, estimate - 1).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
        let admitted = admit_isolated_restore(128, estimate).unwrap();
        assert_eq!(admitted.estimated_bytes(), estimate);
        assert!(admitted
            .validate_and_extract(b"short", &[0; 32], None, Arc::new(AtomicBool::new(false)))
            .is_err());
        let admitted = admit_isolated_restore(128, estimate).unwrap();
        let cancelled = Arc::new(AtomicBool::new(true));
        let result = admitted.validate_and_extract(&[0; 128], &[0; 32], None, cancelled);
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
    }
}
