//! Exact private snapshot readback, never exposed by the HTTP response.
use super::{connect, full_id, invalid, Destination, MAX_PACKAGE_BYTES, VERIFY_DEADLINE};
use std::io;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

async fn exchange(
    mut stream: UnixStream,
    repository: &str,
    snapshot: &str,
    digest: &str,
    size: usize,
) -> io::Result<Vec<u8>> {
    let header = format!("VREAD1 {repository} {snapshot} {digest} {size}\n");
    stream.write_all(header.as_bytes()).await?;
    stream.shutdown().await?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    bytes.resize(size, 0);
    stream.read_exact(&mut bytes).await?;
    if stream.read(&mut [0_u8; 1]).await? != 0 {
        return Err(invalid());
    }
    use sha2::{Digest, Sha256};
    if crate::security::crypto::lower_hex(&Sha256::digest(&bytes)) != digest {
        return Err(invalid());
    }
    Ok(bytes)
}

/// Caller must hold the recovery slot and admit the exact size before reading.
pub(in crate::storage) async fn read(
    destination: Destination,
    repository: &str,
    snapshot: &str,
    digest: &str,
    size: usize,
) -> io::Result<Vec<u8>> {
    if !full_id(repository)
        || !full_id(snapshot)
        || !full_id(digest)
        || !(1..=MAX_PACKAGE_BYTES).contains(&size)
    {
        return Err(invalid());
    }
    tokio::time::timeout(VERIFY_DEADLINE, async {
        exchange(
            connect(destination).await?,
            repository,
            snapshot,
            digest,
            size,
        )
        .await
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[tokio::test]
    async fn readback_rejects_short_extra_and_corrupt_frames() {
        let data = b"fixture";
        let digest = crate::security::crypto::lower_hex(&Sha256::digest(data));
        let repository = "a".repeat(64);
        let snapshot = "b".repeat(64);
        for (reply, valid) in [
            (data.as_slice(), true),
            (b"fixtur".as_slice(), false),
            (b"fixture!".as_slice(), false),
            (b"corrupt".as_slice(), false),
        ] {
            let (client, mut server) = UnixStream::pair().unwrap();
            let response = async {
                let mut header = Vec::new();
                server.read_to_end(&mut header).await.unwrap();
                assert_eq!(
                    header,
                    format!("VREAD1 {repository} {snapshot} {digest} 7\n").as_bytes()
                );
                server.write_all(reply).await.unwrap();
                server.shutdown().await.unwrap();
            };
            let (result, _) = tokio::join!(
                exchange(client, &repository, &snapshot, &digest, data.len()),
                response
            );
            assert_eq!(result.is_ok(), valid);
        }
    }
}
