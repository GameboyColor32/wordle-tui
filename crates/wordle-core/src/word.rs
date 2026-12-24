use crate::CoreError;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const WORD_LENGTH: usize = 5;

// Ordering encodes the strongest evidence available for an on-screen key.
#[derive(Debug, Ord, PartialOrd, Eq, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LetterState {
    Absent,
    Present,
    Correct,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Word([u8; WORD_LENGTH]);

impl Word {
    pub fn new(word: &str) -> Result<Self, CoreError> {
        if !word.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(CoreError::InvalidCharacter);
        }
        let mut bytes: [u8; WORD_LENGTH] = word
            .as_bytes()
            .try_into()
            .map_err(|_| CoreError::InvalidWordLength)?;
        bytes.make_ascii_uppercase();
        Ok(Self(bytes))
    }

    pub fn checked(word: &str) -> Result<Self, CoreError> {
        let word = Self::new(word)?;
        wordle_lexicon::contains(&word.0)
            .then_some(word)
            .ok_or(CoreError::InvalidWord)
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("Word contains validated ASCII")
    }

    pub fn evaluate_against(self, solution: Self) -> [LetterState; WORD_LENGTH] {
        let mut states = [LetterState::Absent; WORD_LENGTH];
        let mut remaining = [0_u8; 26];
        // Consume exact matches before assigning any misplaced letters.
        for ((state, guess), answer) in states.iter_mut().zip(self.0).zip(solution.0) {
            if guess == answer {
                *state = LetterState::Correct;
            } else {
                remaining[usize::from(answer - b'A')] += 1;
            }
        }
        for (state, guess) in states.iter_mut().zip(self.0) {
            let count = &mut remaining[usize::from(guess - b'A')];
            if *state != LetterState::Correct && *count > 0 {
                *state = LetterState::Present;
                *count -= 1;
            }
        }
        states
    }
}

impl TryFrom<String> for Word {
    type Error = CoreError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<Word> for String {
    fn from(word: Word) -> String {
        word.as_str().to_owned()
    }
}

impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LetterState::*;

    #[test]
    fn checked_input_and_deserialization_preserve_invariants() {
        assert_eq!(Word::checked("aPpLe").unwrap().as_str(), "APPLE");
        assert_eq!(Word::checked("éclat"), Err(CoreError::InvalidCharacter));
        assert_eq!(Word::checked("hello!"), Err(CoreError::InvalidCharacter));
        assert_eq!(Word::checked("too"), Err(CoreError::InvalidWordLength));
        assert_eq!(Word::checked("zzzzz"), Err(CoreError::InvalidWord));
        assert!(serde_json::from_str::<Word>(r#""a!bc3""#).is_err());
    }

    #[test]
    fn duplicates_use_only_the_remaining_letters() {
        let score = |a, b| {
            Word::new(a)
                .unwrap()
                .evaluate_against(Word::new(b).unwrap())
        };
        assert_eq!(
            score("alley", "apple"),
            [Correct, Present, Absent, Present, Absent]
        );
        assert_eq!(
            score("speed", "creep"),
            [Absent, Present, Correct, Correct, Absent]
        );
        assert_eq!(
            score("eeeee", "geese"),
            [Absent, Correct, Correct, Absent, Correct]
        );
    }

    #[test]
    fn all_repetition_patterns_match_counting_rule() {
        // Each new symbol represents the next distinct letter across both words.
        fn visit(pair: &mut [u8; 10], at: usize, next: u8) -> usize {
            if at < pair.len() {
                return (b'A'..=next)
                    .map(|c| {
                        pair[at] = c;
                        visit(pair, at + 1, next.max(c + 1))
                    })
                    .sum();
            }
            let (a, b) = pair.split_at(5);
            let parse = |s: &[u8]| Word::new(std::str::from_utf8(s).unwrap()).unwrap();
            let marks = parse(a).evaluate_against(parse(b));
            for (i, &ch) in a.iter().enumerate() {
                let available = (0..5).filter(|&j| b[j] == ch && a[j] != ch).count();
                let rank = (0..i).filter(|&j| a[j] == ch && b[j] != ch).count();
                let expected = if b[i] == ch {
                    Correct
                } else if rank < available {
                    Present
                } else {
                    Absent
                };
                assert_eq!(marks[i], expected);
            }
            1
        }
        assert_eq!(visit(&mut [0; 10], 0, b'A'), 115_975);
    }
}
