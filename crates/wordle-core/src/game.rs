use crate::{CoreError, LetterState, Stats, WORD_LENGTH, Word};
use serde::{Deserialize, Serialize};

pub const MAX_GUESSES: usize = 6;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Guess {
    pub word: Word,
    pub marks: [LetterState; WORD_LENGTH],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    #[default]
    Playing,
    Won,
    Lost,
}

/// The only game state sent to a client. The answer is shown on a loss only.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
pub struct Snapshot {
    pub date: String,
    pub number: u32,
    pub offline: bool,
    pub rows: Vec<Guess>,
    pub outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Word>,
    pub stats: Stats,
}

/// Intentionally neither Debug nor Serialize. Keep the answer server-side.
pub struct Game {
    solution: Word,
    rows: Vec<Guess>,
    outcome: Outcome,
}

impl Game {
    pub fn new(solution: &str) -> Result<Self, CoreError> {
        Ok(Self {
            solution: Word::checked(solution)?,
            rows: Vec::with_capacity(MAX_GUESSES),
            outcome: Outcome::Playing,
        })
    }

    pub fn submit(&mut self, input: &str) -> Result<(), CoreError> {
        if self.outcome != Outcome::Playing {
            return Err(CoreError::Finished);
        }
        let word = Word::checked(input)?;
        self.rows.push(Guess {
            word,
            marks: word.evaluate_against(self.solution),
        });
        if word == self.solution {
            self.outcome = Outcome::Won;
        } else if self.rows.len() == MAX_GUESSES {
            self.outcome = Outcome::Lost;
        }
        Ok(())
    }

    pub fn rows(&self) -> &[Guess] {
        &self.rows
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub fn into_snapshot(self, date: String, number: u32, offline: bool, stats: Stats) -> Snapshot {
        Snapshot {
            date,
            number,
            offline,
            stats,
            rows: self.rows,
            outcome: self.outcome,
            answer: (self.outcome == Outcome::Lost).then_some(self.solution),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_transactional_and_winning_locks_the_board() {
        assert!(Game::new("zzzzz").is_err());
        let mut game = Game::new("apple").unwrap();
        assert_eq!(game.submit("12345"), Err(CoreError::InvalidCharacter));
        assert_eq!(game.submit("zzzzz"), Err(CoreError::InvalidWord));
        assert!(game.rows().is_empty());
        game.submit("APPLE").unwrap();
        assert_eq!(game.outcome(), Outcome::Won);
        assert_eq!(game.submit("crane"), Err(CoreError::Finished));
        assert_eq!(game.rows().len(), 1);
    }

    #[test]
    fn last_turn_can_win_or_lose() {
        for last in ["crane", "apple"] {
            let mut game = Game::new("apple").unwrap();
            for _ in 1..MAX_GUESSES {
                game.submit("alley").unwrap();
                assert_eq!(game.outcome(), Outcome::Playing);
            }
            game.submit(last).unwrap();
            assert_eq!(game.submit("apple"), Err(CoreError::Finished));
            let view = game.into_snapshot(String::new(), 0, false, Stats::default());
            if last == "apple" {
                assert_eq!(view.outcome, Outcome::Won);
            } else {
                assert_eq!(view.outcome, Outcome::Lost);
                assert_eq!(view.answer.unwrap().as_str(), "APPLE");
            }
        }
    }

    #[test]
    fn answer_is_absent_during_play() {
        let mut game = Game::new("apple").unwrap();
        game.submit("crane").unwrap();
        let view = game.into_snapshot(String::new(), 0, false, Stats::default());
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("APPLE") && !json.contains("answer"));
    }
}
