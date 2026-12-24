//! Daily game rules. No I/O, clock, terminal, or knowledge of player identity.
mod error;
mod game;
mod stats;
mod word;

pub use error::CoreError;
pub use game::{Game, Guess, MAX_GUESSES, Outcome, Snapshot};
pub use stats::Stats;
pub use word::{LetterState, WORD_LENGTH, Word};

/// A submission is tied to the exact board the player saw. Retries and two
/// sessions using one identity can never consume two turns for the same row.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub date: String,
    pub row: usize,
    pub word: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Update {
    pub view: Snapshot,
    pub error: Option<String>,
}
