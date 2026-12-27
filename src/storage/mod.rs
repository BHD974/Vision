pub(crate) mod json_file;

/// Closed administrator recovery preview.
pub(crate) mod recovery;

/// Bounded local capture foundation for Recovery, not an execution route.
#[cfg(target_os = "linux")]
pub mod recovery_capture;

/// Closed Recovery member identifiers shared by preview and capture.
pub mod recovery_member;

/// Capture of existing encrypted integration settings under their owner locks.
#[cfg(target_os = "linux")]
pub mod recovery_settings;

/// Coordinated personal documents, with no route or plaintext staging.
#[cfg(target_os = "linux")]
pub mod recovery_personal;

/// Bounded SQLite online backup into memory, before repository encryption.
#[cfg(target_os = "linux")]
pub mod recovery_sqlite;

/// Recovery of only the verified current Global Playback database.
#[cfg(target_os = "linux")]
pub mod recovery_playback;

/// Composes verified captures; no archive or transfer route.
#[cfg(target_os = "linux")]
pub mod recovery_bundle;

/// Private Unix transport to a separately provisioned encrypted runner.
#[cfg(target_os = "linux")]
pub mod recovery_transport;

/// Explicit administrator execution and durable recovery job journal.
#[cfg(target_os = "linux")]
pub(crate) mod recovery_jobs;
