//! Event-driven Ratatui UI shared by local terminals, SSH and WebAssembly.
mod animation;
mod board;
mod screen;

pub use board::{Board, KEY_ROWS, Keyboard, theme};
pub use screen::{MIN_HEIGHT, MIN_WIDTH, Screen};

use animation::{Animation, Effect};
use wordle_core::{LetterState, Outcome, Snapshot, Submission, Update, WORD_LENGTH};

#[derive(Clone, Copy, Eq, PartialEq, Debug, Default)]
pub enum Panel {
    #[default]
    Game,
    Help,
    Stats,
    Settings,
    Share,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Letter(char),
    Backspace,
    Enter,
    Help,
    Stats,
    Settings,
    Contrast,
    Motion,
    Share,
    Escape,
    Quit,
}

impl Key {
    pub fn from_char(ch: char) -> Option<Self> {
        match ch {
            'a'..='z' | 'A'..='Z' => Some(Self::Letter(ch.to_ascii_uppercase())),
            '?' => Some(Self::Help),
            '/' => Some(Self::Settings),
            '1' => Some(Self::Contrast),
            '2' => Some(Self::Motion),
            '#' => Some(Self::Share),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum Action {
    None,
    Quit,
    Submit(Submission),
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Settings {
    pub contrast: bool,
    pub reduce_motion: bool,
}

#[derive(Clone, Copy)]
pub struct Tile {
    pub letter: Option<char>,
    pub state: Option<LetterState>,
    pub active: bool,
    pub scale: u8,
}

pub struct App {
    pub view: Snapshot,
    pub settings: Settings,
    pub panel: Panel,
    draft: String,
    pending: bool,
    animation: Option<Animation>,
    notice: Option<(String, u64)>,
    now: u64,
}

impl App {
    pub fn new(view: Snapshot) -> Self {
        Self {
            view,
            settings: Settings::default(),
            panel: Panel::Game,
            draft: String::with_capacity(WORD_LENGTH),
            pending: false,
            animation: None,
            notice: None,
            now: 0,
        }
    }

    /// All time is monotonic milliseconds supplied by the host.
    pub fn advance(&mut self, now: u64) {
        self.now = now;
        if self.animation.is_some_and(|a| a.finished(now)) {
            self.animation = None;
        }
        if self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.notice = None;
        }
    }

    /// No polling or network traffic is needed while nothing is changing.
    pub fn next_frame(&self) -> Option<u64> {
        if self.animation.is_some() {
            Some(33)
        } else {
            self.notice
                .as_ref()
                .map(|(_, until)| until.saturating_sub(self.now))
        }
    }

    pub fn revealing(&self) -> bool {
        matches!(
            self.animation,
            Some(Animation {
                effect: Effect::Flip,
                ..
            })
        )
    }

    pub fn finished(&self) -> bool {
        self.view.outcome != Outcome::Playing && !self.revealing()
    }

    pub fn key(&mut self, key: Key) -> Action {
        let typing = matches!(key, Key::Letter(_)) && self.view.outcome == Outcome::Playing;
        match key {
            Key::Quit => return Action::Quit,
            Key::Escape if self.panel != Panel::Game => self.panel = Panel::Game,
            Key::Escape => return Action::Quit,
            _ if self.pending => (),
            // A typist starting the next row may finish the reveal early.
            // Enter alone can never submit twice or skip the final result.
            _ if self.revealing() && !typing => (),
            Key::Help => self.toggle(Panel::Help),
            Key::Stats => self.toggle(Panel::Stats),
            Key::Settings => self.toggle(Panel::Settings),
            Key::Share if self.finished() => self.toggle(Panel::Share),
            Key::Contrast => self.settings.contrast = !self.settings.contrast,
            Key::Motion => {
                self.settings.reduce_motion = !self.settings.reduce_motion;
                self.animation = None;
            }
            Key::Enter if self.panel != Panel::Game => self.panel = Panel::Game,
            _ if self.panel != Panel::Game => (),
            Key::Enter if self.finished() => self.panel = Panel::Stats,
            _ if self.finished() => (),
            Key::Letter(c) if c.is_ascii_alphabetic() && self.draft.len() < WORD_LENGTH => {
                self.edit();
                self.draft.push(c.to_ascii_uppercase());
            }
            Key::Backspace => {
                self.edit();
                self.draft.pop();
            }
            Key::Enter if self.draft.len() != WORD_LENGTH => self.reject("Enter five letters"),
            Key::Enter => {
                self.pending = true;
                self.notice = None;
                return Action::Submit(Submission {
                    date: self.view.date.clone(),
                    row: self.view.rows.len(),
                    word: self.draft.clone(),
                });
            }
            _ => (),
        }
        Action::None
    }

    fn edit(&mut self) {
        self.notice = None;
        self.animation = None;
    }

    fn toggle(&mut self, target: Panel) {
        self.panel = if self.panel == target {
            Panel::Game
        } else {
            target
        };
    }

    pub fn apply(&mut self, update: Update) {
        self.pending = false;
        let same = self.view.date == update.view.date && self.view.rows == update.view.rows;
        self.view = update.view;
        if !same {
            self.draft.clear();
        }
        if let Some(error) = update.error {
            self.reject(&error);
        } else if !same {
            self.notice = None;
            self.animate(Effect::Flip);
        }
    }

    /// Use for recoverable transport errors as well as local validation.
    pub fn reject(&mut self, message: &str) {
        self.pending = false;
        self.notice = Some((message.to_owned(), self.now + 1800));
        self.animate(Effect::Shake);
    }

    fn animate(&mut self, effect: Effect) {
        if !self.settings.reduce_motion {
            self.animation = Some(Animation {
                effect,
                start: self.now,
            });
        }
    }

    pub fn shake(&self) -> i16 {
        self.animation.map_or(0, |a| a.shake(self.now))
    }

    pub fn tile(&self, row: usize, column: usize) -> Tile {
        if let Some(guess) = self.view.rows.get(row) {
            let (show, scale) = match self.animation {
                Some(a) if row + 1 == self.view.rows.len() => a.flip(self.now, column),
                _ => (true, 100),
            };
            Tile {
                letter: guess
                    .word
                    .as_str()
                    .as_bytes()
                    .get(column)
                    .copied()
                    .map(char::from),
                state: guess.marks.get(column).copied().filter(|_| show),
                active: false,
                scale,
            }
        } else {
            let active = row == self.view.rows.len()
                && self.view.outcome == Outcome::Playing
                && !self.revealing();
            Tile {
                letter: self
                    .draft
                    .as_bytes()
                    .get(column)
                    .copied()
                    .filter(|_| active)
                    .map(char::from),
                state: None,
                active,
                scale: 100,
            }
        }
    }

    pub fn keyboard(&self) -> [Option<LetterState>; 26] {
        let mut keys = [None; 26];
        for (row, guess) in self.view.rows.iter().enumerate() {
            for (column, letter) in guess.word.as_str().bytes().enumerate() {
                let key = &mut keys[usize::from(letter - b'A')];
                *key = (*key).max(self.tile(row, column).state);
            }
        }
        keys
    }

    pub fn message(&self) -> String {
        if let Some((notice, _)) = &self.notice {
            return notice.clone();
        }
        if self.pending {
            return "Checking…".into();
        }
        if self.revealing() {
            return String::new();
        }
        match self.view.outcome {
            Outcome::Playing => String::new(),
            Outcome::Won => format!("Solved in {}/6  ·  Well played!", self.view.rows.len()),
            Outcome::Lost => format!(
                "The word was {}",
                self.view.answer.map(String::from).unwrap_or_default()
            ),
        }
    }

    pub fn share(&self) -> String {
        if !self.finished() {
            return String::new();
        }
        let score = if self.view.outcome == Outcome::Won {
            self.view.rows.len().to_string()
        } else {
            "X".into()
        };
        let mut text = format!("Quackword #{} {score}/6", self.view.number);
        if self.view.offline {
            text.push_str(" (offline)");
        }
        for guess in &self.view.rows {
            text.push('\n');
            for mark in guess.marks {
                text.push(match (mark, self.settings.contrast) {
                    (LetterState::Absent, _) => '⬛',
                    (LetterState::Present, false) => '🟨',
                    (LetterState::Correct, false) => '🟩',
                    (LetterState::Present, true) => '🟧',
                    (LetterState::Correct, true) => '🟦',
                });
            }
        }
        text
    }
}
