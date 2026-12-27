use super::*;

#[derive(Deserialize, Serialize)]
pub(super) struct StatusExtra {
    error_detail: Option<Failure>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Failure {
    DiskFull,
    InvalidDestination,
    FileNotFound,
    ConnectionFailed,
    AuthenticationFailed,
    Timeout,
    #[serde(other)]
    Unknown,
}
