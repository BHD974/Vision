//! Bounded plaintext transport package, intended only for the isolated restic runner.
//! It is NOT a cryptographic format and must never be saved or returned by an API.
use super::{check, invalid, Entry, Manifest, Member};
use base64::{engine::general_purpose::STANDARD, write::EncoderWriter};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::atomic::AtomicBool,
};

pub(super) const MAX_PACKAGE_BYTES: usize = 176 * 1024 * 1024;
/// The only logical filename to be backed up by the isolated runner.
const PACKAGE_NAME: &str = "vision-recovery-v1.json";

/// Fully prepared in-memory package. Do not log, serialize or persist in plaintext.
pub struct PreparedPackage {
    bytes: Vec<u8>,
    digest: [u8; 32],
}

/// Readback equality evidence, not proof of encryption or live restorability.
pub struct VerifiedReadback {
    snapshot_id: String,
}

impl VerifiedReadback {
    /// Full repository snapshot ID supplied by the independently trusted runner.
    pub fn snapshot_id(&self) -> &str {
        &self.snapshot_id
    }
}

impl PreparedPackage {
    /// Fixed logical filename, independent of user input and host paths.
    pub fn filename(&self) -> &'static str {
        PACKAGE_NAME
    }

    /// Private transport bytes; only a trusted encrypted repository runner may receive them.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// SHA-256 of the entire transport package.
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Writes a bounded, length-and-digest framed package to a trusted runner.
    ///
    /// # Errors
    /// Propagates an incomplete write. The caller must close the stream and
    /// verify the runner exit status; never persist this frame in plaintext.
    pub fn write_runner_frame(&self, mut output: impl Write) -> io::Result<()> {
        writeln!(
            output,
            "VREC1 {} {}",
            self.bytes.len(),
            crate::security::crypto::lower_hex(&self.digest)
        )?;
        output.write_all(&self.bytes)?;
        output.flush()
    }

    /// Checks full actual readback bytes and a full restic snapshot identifier.
    ///
    /// # Errors
    /// Rejects partial IDs, unequal size or digest and unverified producer status.
    /// This does not run restic, validate the repository or establish key independence.
    pub fn verify_readback(
        &self,
        snapshot_id: &str,
        backup_succeeded: bool,
        dump_succeeded: bool,
        readback: &[u8],
    ) -> io::Result<VerifiedReadback> {
        if !backup_succeeded
            || !dump_succeeded
            || snapshot_id.len() != 64
            || !snapshot_id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || readback.len() != self.bytes.len()
            || readback != self.bytes
        {
            return Err(invalid("Recovery repository readback differs"));
        }
        Ok(VerifiedReadback {
            snapshot_id: snapshot_id.to_owned(),
        })
    }
}

struct Bounded {
    bytes: Vec<u8>,
}

impl Write for Bounded {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > MAX_PACKAGE_BYTES.saturating_sub(self.bytes.len()) {
            return Err(invalid("Recovery package exceeds size limit"));
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn json(output: &mut Bounded, value: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer(output, value).map_err(|_| invalid("Recovery package encoding failed"))
}

pub(super) fn encode(
    manifest: Manifest,
    entries: BTreeMap<Member, Entry>,
    cancelled: &AtomicBool,
) -> io::Result<PreparedPackage> {
    let mut output = Bounded { bytes: Vec::new() };
    output.write_all(b"{\"manifest\":")?;
    json(&mut output, &manifest)?;
    output.write_all(b",\"payloads\":[")?;
    let mut first = true;
    for (member, entry) in entries {
        check(cancelled)?;
        let Some(payload) = entry.payload else {
            continue;
        };
        if !first {
            output.write_all(b",")?;
        }
        first = false;
        output.write_all(b"{\"member\":")?;
        json(&mut output, &member)?;
        output.write_all(b",\"base64\":\"")?;
        {
            let mut writer = EncoderWriter::new(&mut output, &STANDARD);
            for chunk in payload.bytes().chunks(64 * 1024) {
                check(cancelled)?;
                writer.write_all(chunk)?;
            }
            writer.finish()?;
        }
        output.write_all(b"\"}")?;
    }
    output.write_all(b"]}")?;
    check(cancelled)?;
    let digest = Sha256::digest(&output.bytes).into();
    check(cancelled)?;
    Ok(PreparedPackage {
        bytes: output.bytes,
        digest,
    })
}
