#[derive(Clone, Copy, Debug, thiserror::Error, Eq, PartialEq)]
pub enum CoreError {
    #[error("Enter five letters")]
    InvalidWordLength,
    #[error("Use letters A to Z")]
    InvalidCharacter,
    #[error("Today's game is over")]
    Finished,
    #[error("Not in the word list")]
    InvalidWord,
}
