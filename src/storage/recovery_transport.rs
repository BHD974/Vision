//! Closed Unix transport. No HTTP, process spawning, or automatic retries.
use super::recovery_bundle::PreparedPackage;

/// Private bounded advisory retention protocol.
#[path = "recovery_retention_transport.rs"]
pub(super) mod retention;

#[path = "recovery_readback_transport.rs"]
pub(super) mod readback;
use serde::{Deserialize, Serialize};
use std::{
    io,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

/// Closed, operator-provisioned destinations; never a client-supplied path.
#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Destination {
    #[default]
    Local,
    Sftp,
    S3,
}

impl Destination {
    /// All recognized destination IDs in display order.
    pub(super) const ALL: [Self; 3] = [Self::Local, Self::Sftp, Self::S3];

    fn socket(self) -> &'static Path {
        Path::new(match self {
            Self::Local => "/run/vision-recovery/runner.sock",
            Self::Sftp => "/run/vision-recovery-sftp/runner.sock",
            Self::S3 => "/run/vision-recovery-s3/runner.sock",
        })
    }
}
const MAX_RECEIPT_BYTES: u64 = 1024;
const DEADLINE: Duration = Duration::from_secs(270);
const PROBE_DEADLINE: Duration = Duration::from_secs(20);
const VERIFY_DEADLINE: Duration = Duration::from_secs(170);
const MAX_PACKAGE_BYTES: usize = 176 * 1024 * 1024;

/// Authenticated config identity observed by the fixed runner, not a backup proof.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct RepositoryIdentity {
    schema: u8,
    repository_id: String,
    repository_version: u8,
}

impl RepositoryIdentity {
    /// Full authenticated logical Restic repository identifier.
    pub(super) fn id(&self) -> &str {
        &self.repository_id
    }
}

fn parse_identity(bytes: &[u8]) -> io::Result<RepositoryIdentity> {
    let identity: RepositoryIdentity = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if identity.schema != 1
        || !matches!(identity.repository_version, 1 | 2)
        || identity.repository_id.len() != 64
        || !identity
            .repository_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid());
    }
    Ok(identity)
}

/// Receipt from the trusted local runner, not proof of live restorability.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Receipt {
    schema: u8,
    snapshot_id: String,
    repository_id: String,
    sha256: String,
    bytes: usize,
    readback_verified: bool,
}

impl Receipt {
    /// Full Restic snapshot identifier, safe to record in a protected job.
    pub fn snapshot_id(&self) -> &str {
        &self.snapshot_id
    }

    /// Full repository identifier confirmed by the runner.
    pub fn repository_id(&self) -> &str {
        &self.repository_id
    }

    /// Checksum of the exact package confirmed by the runner.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Length of the confirmed package.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Recovery runner receipt unverified",
    )
}

fn uid() -> u32 {
    // SAFETY: geteuid has no arguments or memory access.
    unsafe { libc::geteuid() }
}

fn trusted_socket(path: &Path) -> io::Result<()> {
    let owner = uid();
    let root = path.parent().ok_or_else(invalid)?;
    let directory = super::recovery_capture::pin_root(root)?;
    let directory = directory.metadata()?;
    let socket = std::fs::symlink_metadata(path)?;
    if owner == 0
        || directory.uid() != owner
        || directory.mode() & 0o077 != 0
        || !socket.file_type().is_socket()
        || socket.uid() != owner
        || socket.mode() & 0o777 != 0o600
    {
        return Err(invalid());
    }
    Ok(())
}

fn parse_receipt(
    package: &PreparedPackage,
    repository_id: &str,
    bytes: &[u8],
) -> io::Result<Receipt> {
    let receipt: Receipt = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if receipt.schema != 1
        || !receipt.readback_verified
        || receipt.repository_id != repository_id
        || receipt.bytes != package.bytes().len()
        || receipt.sha256 != crate::security::crypto::lower_hex(&package.digest())
        || receipt.snapshot_id.len() != 64
        || !receipt
            .snapshot_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid());
    }
    Ok(receipt)
}

async fn exchange(
    mut stream: UnixStream,
    package: &PreparedPackage,
    repository_id: &str,
    request_id: &str,
) -> io::Result<Receipt> {
    let header = format!(
        "VREC3 {} {} {} {}\n",
        package.bytes().len(),
        crate::security::crypto::lower_hex(&package.digest()),
        repository_id,
        request_id
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(package.bytes()).await?;
    stream.shutdown().await?;
    parse_receipt(package, repository_id, &read_response(stream).await?)
}

async fn read_response(stream: UnixStream) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream
        .take(MAX_RECEIPT_BYTES + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}

async fn connect(destination: Destination) -> io::Result<UnixStream> {
    let path = destination.socket();
    trusted_socket(path)?;
    let stream = UnixStream::connect(path).await?;
    if stream.peer_cred()?.uid() != uid() {
        return Err(invalid());
    }
    Ok(stream)
}

async fn probe_exchange(mut stream: UnixStream) -> io::Result<RepositoryIdentity> {
    stream.write_all(b"VPROBE1\n").await?;
    stream.shutdown().await?;
    parse_identity(&read_response(stream).await?)
}

/// Explicit read-only repository config probe through the trusted local runner.
pub(super) async fn probe_repository(destination: Destination) -> io::Result<RepositoryIdentity> {
    tokio::time::timeout(PROBE_DEADLINE, async {
        probe_exchange(connect(destination).await?).await
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

fn full_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

async fn verify_exchange(
    mut stream: UnixStream,
    repository_id: &str,
    snapshot_id: &str,
    sha256: &str,
    bytes: usize,
) -> io::Result<Receipt> {
    let header = format!("VVERIFY1 {repository_id} {snapshot_id} {sha256} {bytes}\n");
    stream.write_all(header.as_bytes()).await?;
    stream.shutdown().await?;
    let receipt: Receipt =
        serde_json::from_slice(&read_response(stream).await?).map_err(|_| invalid())?;
    if receipt.schema != 1
        || !receipt.readback_verified
        || receipt.repository_id != repository_id
        || receipt.snapshot_id != snapshot_id
        || receipt.sha256 != sha256
        || receipt.bytes != bytes
    {
        return Err(invalid());
    }
    Ok(receipt)
}

/// Reads only an exact snapshot and checks the durable dispatch evidence.
pub(super) async fn verify_snapshot(
    destination: Destination,
    repository_id: &str,
    snapshot_id: &str,
    sha256: &str,
    bytes: usize,
) -> io::Result<Receipt> {
    if !full_id(repository_id)
        || !full_id(snapshot_id)
        || !full_id(sha256)
        || !(1..=MAX_PACKAGE_BYTES).contains(&bytes)
    {
        return Err(invalid());
    }
    tokio::time::timeout(VERIFY_DEADLINE, async {
        verify_exchange(
            connect(destination).await?,
            repository_id,
            snapshot_id,
            sha256,
            bytes,
        )
        .await
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

/// Bounded request-tag discovery; a candidate is not a verified receipt.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Discovery {
    schema: u8,
    repository_id: String,
    request_id: String,
    status: String,
    pub(super) snapshot_id: Option<String>,
}

fn parse_discovery(repository: &str, request: &str, data: &[u8]) -> io::Result<Discovery> {
    let result: Discovery = serde_json::from_slice(data).map_err(|_| invalid())?;
    if result.schema != 1
        || result.repository_id != repository
        || result.request_id != request
        || !match (result.status.as_str(), &result.snapshot_id) {
            ("found", Some(id)) => full_id(id),
            ("missing" | "ambiguous", None) => true,
            _ => false,
        }
    {
        return Err(invalid());
    }
    Ok(result)
}

pub(super) async fn discover_snapshot(
    destination: Destination,
    repository: &str,
    request: &str,
) -> io::Result<Discovery> {
    if !full_id(repository) || !request_id_valid(request) {
        return Err(invalid());
    }
    tokio::time::timeout(VERIFY_DEADLINE, async {
        let mut stream = connect(destination).await?;
        let header = format!("VDISCOVER1 {repository} {request}\n");
        stream.write_all(header.as_bytes()).await?;
        stream.shutdown().await?;
        parse_discovery(repository, request, &read_response(stream).await?)
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

fn request_id_valid(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Checks the fixed socket without transferring a package.
pub(super) fn ready(destination: Destination) -> bool {
    trusted_socket(destination.socket()).is_ok()
}

/// Sends a prepared package only to the selected owner-controlled Unix runner.
///
/// # Errors
/// Missing socket, peer mismatch, timeout or malformed/missing receipt fails.
/// Once any bytes are sent, the outcome may be uncertain even on error.
/// The caller must persist that uncertainty and must never retry automatically.
/// This is an internal primitive, not an administrator authorization boundary.
pub(super) async fn send_package(
    destination: Destination,
    package: &PreparedPackage,
    repository_id: &str,
    request_id: &str,
) -> io::Result<Receipt> {
    if !full_id(repository_id) || !request_id_valid(request_id) {
        return Err(invalid());
    }
    let operation = async {
        exchange(
            connect(destination).await?,
            package,
            repository_id,
            request_id,
        )
        .await
    };
    tokio::time::timeout(DEADLINE, operation)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

#[cfg(test)]
#[path = "recovery_transport_tests.rs"]
mod tests;
