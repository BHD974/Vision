//! SQLite capture and isolated read-only validation; no temporary database files.
use rusqlite::{backup::Backup, backup::StepResult, ffi, Connection, DatabaseName};
use sha2::{Digest, Sha256};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
const PAGES_PER_STEP: i32 = 128;
const MAX_CAPTURE_TIME: Duration = Duration::from_secs(5);
const MAX_VALIDATION_TIME: Duration = Duration::from_secs(5);
const SQLITE_HEADER_BYTES: usize = 100;
const SQLITE_READ_PADDING: usize = 20;

/// A consistent database image in memory, not a repository backup.
pub struct SqliteCapture {
    bytes: Vec<u8>,
    digest: [u8; 32],
}

impl SqliteCapture {
    /// Returns private database bytes for the future encrypted archive.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Returns a checksum of the captured image.
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn sqlite_error(_: rusqlite::Error) -> io::Error {
    invalid("SQLite recovery capture failed")
}

fn check(deadline: Instant, cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}

fn dimensions(source: &Connection, limit: u64) -> io::Result<(u64, u64)> {
    let count: u64 = source
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .map_err(sqlite_error)?;
    let size: u64 = source
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .map_err(sqlite_error)?;
    if count == 0 || !size.is_power_of_two() || !(512..=65_536).contains(&size) {
        return Err(invalid("Invalid SQLite snapshot dimensions"));
    }
    let bytes = count
        .checked_mul(size)
        .filter(|bytes| *bytes <= limit)
        .ok_or_else(|| invalid("SQLite snapshot exceeds size limit"))?;
    Ok((size, bytes))
}

fn copy_snapshot(
    source: &Connection,
    limit: u64,
    deadline: Instant,
    cancelled: &AtomicBool,
) -> io::Result<SqliteCapture> {
    check(deadline, cancelled)?;
    let (page_size, expected_size) = dimensions(source, limit)?;
    let mut target = Connection::open_in_memory().map_err(sqlite_error)?;
    target
        .pragma_update(None, "page_size", page_size)
        .map_err(sqlite_error)?;
    target
        .pragma_update(None, "temp_store", "MEMORY")
        .map_err(sqlite_error)?;
    {
        let backup = Backup::new(source, &mut target).map_err(sqlite_error)?;
        loop {
            check(deadline, cancelled)?;
            let step = backup.step(PAGES_PER_STEP).map_err(sqlite_error)?;
            if matches!(step, StepResult::Done) {
                break;
            }
            if !matches!(step, StepResult::More) {
                return Err(invalid("SQLite backup busy or interrupted"));
            }
            let progress = backup.progress();
            let pages = u64::try_from(progress.pagecount)
                .map_err(|_| invalid("Invalid SQLite backup page count"))?;
            if pages.checked_mul(page_size) != Some(expected_size) {
                return Err(invalid("SQLite snapshot dimensions changed"));
            }
        }
    }
    check(deadline, cancelled)?;
    let integrity: String = target
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(sqlite_error)?;
    if integrity != "ok" {
        return Err(invalid("SQLite snapshot integrity check failed"));
    }
    check(deadline, cancelled)?;
    let image = target.serialize(DatabaseName::Main).map_err(sqlite_error)?;
    if image.len() as u64 != expected_size {
        return Err(invalid("SQLite image size mismatch"));
    }
    let bytes = image.to_vec();
    let digest = Sha256::digest(&bytes).into();
    check(deadline, cancelled)?;
    Ok(SqliteCapture { bytes, digest })
}

/// Captures a previously verified source using one read transaction.
///
/// # Errors
/// Returns an error for excessive size, cancellation, timeout, SQLite failure
/// or integrity mismatch. The caller must establish the correct source binding
/// and safe opening policy, and set a bounded SQLite busy timeout.
/// No database content is written to the source or a staging file.
pub fn capture_sqlite(
    source: &mut Connection,
    cancelled: &AtomicBool,
) -> io::Result<SqliteCapture> {
    capture_checked(source, cancelled, |_| Ok(()))
}

/// Validates the owner's schema within the same transaction as the backup.
pub(super) fn capture_checked(
    source: &mut Connection,
    cancelled: &AtomicBool,
    validate: impl FnOnce(&Connection) -> io::Result<()>,
) -> io::Result<SqliteCapture> {
    let deadline = Instant::now() + MAX_CAPTURE_TIME;
    check(deadline, cancelled)?;
    let transaction = source.transaction().map_err(sqlite_error)?;
    // Establish the read snapshot before inspecting its page dimensions.
    transaction
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
            row.get::<_, u64>(0)
        })
        .map_err(sqlite_error)?;
    dimensions(&transaction, MAX_SNAPSHOT_BYTES)?;
    validate(&transaction)?;
    copy_snapshot(&transaction, MAX_SNAPSHOT_BYTES, deadline, cancelled)
}

/// Validates a complete archived SQLite image in a fresh read-only memory database.
/// The original image is never changed. Only an internal copy's WAL format
/// markers are normalized for SQLite's in-memory deserialize API.
///
/// # Errors
/// Rejects invalid headers, size mismatches, failed integrity or owner checks,
/// allocation failure, timeout and cancellation.
pub(crate) fn validate_snapshot(
    bytes: &[u8],
    cancelled: Arc<AtomicBool>,
    validate: impl FnOnce(&Connection) -> io::Result<()>,
) -> io::Result<()> {
    let deadline = Instant::now() + MAX_VALIDATION_TIME;
    check(deadline, &cancelled)?;
    if bytes.len() < SQLITE_HEADER_BYTES
        || bytes.len() as u64 > MAX_SNAPSHOT_BYTES
        || !bytes.starts_with(b"SQLite format 3\0")
        || !matches!(&bytes[18..20], [1, 1] | [2, 2])
    {
        return Err(invalid("Invalid recovery SQLite header"));
    }
    let raw_page_size = u16::from_be_bytes([bytes[16], bytes[17]]);
    let page_size = if raw_page_size == 1 {
        65_536
    } else {
        usize::from(raw_page_size)
    };
    if !page_size.is_power_of_two()
        || !(512..=65_536).contains(&page_size)
        || !bytes.len().is_multiple_of(page_size)
    {
        return Err(invalid("Invalid recovery SQLite page size"));
    }
    let db = Connection::open_in_memory().map_err(sqlite_error)?;
    let allocation = bytes.len() + SQLITE_READ_PADDING;
    // SAFETY: bounded allocation; SQLite owns the buffer after deserialize
    // (including on failure). The padded tail is initialized for malformed reads.
    let result = unsafe {
        let data = ffi::sqlite3_malloc(allocation as i32).cast::<u8>();
        if data.is_null() {
            return Err(invalid("Recovery SQLite allocation failed"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        std::ptr::write_bytes(data.add(bytes.len()), 0, SQLITE_READ_PADDING);
        // SQLite deserialize cannot open WAL-mode images. The online backup
        // is self-contained; change only the private validation copy.
        *data.add(18) = 1;
        *data.add(19) = 1;
        ffi::sqlite3_deserialize(
            db.handle(),
            c"main".as_ptr(),
            data,
            bytes.len() as i64,
            allocation as i64,
            ffi::SQLITE_DESERIALIZE_FREEONCLOSE | ffi::SQLITE_DESERIALIZE_READONLY,
        )
    };
    if result != ffi::SQLITE_OK {
        return Err(invalid("Recovery SQLite deserialize failed"));
    }
    let interrupt = cancelled.clone();
    db.progress_handler(
        1000,
        Some(move || interrupt.load(Ordering::Acquire) || Instant::now() >= deadline),
    );
    db.pragma_update(None, "trusted_schema", false)
        .map_err(sqlite_error)?;
    db.pragma_update(None, "query_only", true)
        .map_err(sqlite_error)?;
    db.pragma_update(None, "temp_store", "MEMORY")
        .map_err(sqlite_error)?;
    let (_, actual) = dimensions(&db, MAX_SNAPSHOT_BYTES)?;
    if actual != bytes.len() as u64 {
        return Err(invalid("Recovery SQLite image size mismatch"));
    }
    let integrity: String = db
        .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))
        .map_err(sqlite_error)?;
    if integrity != "ok" {
        return Err(invalid("Recovery SQLite integrity check failed"));
    }
    check(deadline, &cancelled)?;
    validate(&db)?;
    check(deadline, &cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let mut random = [0u8; 16];
            OsRng.fill_bytes(&mut random);
            let dir = std::env::temp_dir().join(format!(
                "vision-recovery-sqlite-{:032x}",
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
    fn backup_preserves_one_committed_wal_generation() {
        let fixture = Fixture::new();
        let path = fixture.0.join("fixture.sqlite");
        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE items(value INTEGER);
                 INSERT INTO items VALUES(1);",
            )
            .unwrap();
        let mut reader =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let transaction = reader.transaction().unwrap();
        let count: u64 = transaction
            .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        writer.execute("INSERT INTO items VALUES(2)", []).unwrap();
        let capture = copy_snapshot(
            &transaction,
            MAX_SNAPSHOT_BYTES,
            Instant::now() + MAX_CAPTURE_TIME,
            &AtomicBool::new(false),
        )
        .unwrap();
        let output = fixture.0.join("synthetic-restored.sqlite");
        fs::write(&output, capture.bytes()).unwrap();
        let restored = Connection::open(&output).unwrap();
        let count: u64 = restored
            .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let count: u64 = writer
            .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn validates_read_only_wal_copy_and_rejects_bad_images() {
        let fixture = Fixture::new();
        let path = fixture.0.join("validation.sqlite");
        let mut source = Connection::open(&path).unwrap();
        source
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE items(value INTEGER);
                 INSERT INTO items VALUES(42);",
            )
            .unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let capture = capture_sqlite(&mut source, &cancelled).unwrap();
        let original = capture.bytes().to_vec();
        validate_snapshot(&original, cancelled.clone(), |db| {
            let value: i64 = db
                .query_row("SELECT value FROM items", [], |row| row.get(0))
                .map_err(sqlite_error)?;
            assert_eq!(value, 42);
            assert!(db.execute("DELETE FROM items", []).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(capture.bytes(), original);
        let mut corrupt = original.clone();
        corrupt[0] = 0;
        assert!(validate_snapshot(&corrupt, cancelled.clone(), |_| Ok(())).is_err());
        let mut corrupt = original.clone();
        corrupt[100] = 0;
        assert!(validate_snapshot(&corrupt, cancelled.clone(), |_| Ok(())).is_err());
        let truncated = &original[..original.len() - 1];
        assert!(validate_snapshot(truncated, cancelled.clone(), |_| Ok(())).is_err());
        cancelled.store(true, Ordering::Release);
        assert!(validate_snapshot(&original, cancelled, |_| Ok(())).is_err());
    }

    #[test]
    fn captures_nondefault_page_size_and_checksum() {
        let mut source = Connection::open_in_memory().unwrap();
        source
            .execute_batch("PRAGMA page_size=8192; CREATE TABLE items(value INTEGER);")
            .unwrap();
        let capture = capture_sqlite(&mut source, &AtomicBool::new(false)).unwrap();
        assert_eq!(capture.bytes().len() % 8192, 0);
        let digest: [u8; 32] = Sha256::digest(capture.bytes()).into();
        assert_eq!(capture.digest(), digest);
        assert!(source.is_autocommit());
    }

    #[test]
    fn rejects_cancelled_expired_and_oversized_captures() {
        let mut source = Connection::open_in_memory().unwrap();
        source
            .execute_batch("CREATE TABLE items(value INTEGER);")
            .unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(capture_sqlite(&mut source, &cancelled).is_err());
        let active = AtomicBool::new(false);
        let oversized = copy_snapshot(&source, 1, Instant::now() + MAX_CAPTURE_TIME, &active);
        assert!(oversized.is_err());
        let expired = copy_snapshot(&source, MAX_SNAPSHOT_BYTES, Instant::now(), &active);
        assert!(expired.is_err());
        assert!(source.is_autocommit());
    }
}
