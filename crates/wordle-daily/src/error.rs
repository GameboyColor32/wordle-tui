#[derive(Debug, thiserror::Error)]
pub enum DailyError {
    #[error("could not access puzzle cache")]
    Io(#[from] std::io::Error),
    #[error("invalid puzzle data")]
    Json(#[from] serde_json::Error),
    #[error("cache worker did not complete")]
    Worker(#[from] tokio::task::JoinError),
    #[error("puzzle cache busy")]
    Busy,
}
