//! The browser is a small DOM backend for two Ratatui widgets. It receives
//! rendered symbols and colors, never the secret word or the answer list.
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::Color,
    widgets::Widget,
};
use serde::Serialize;
use wasm_bindgen::prelude::*;
use wordle_app::{Action, App, Board, KEY_ROWS, Key, Keyboard, Panel};
use wordle_core::{LetterState, MAX_GUESSES, Outcome, Stats, Update, WORD_LENGTH};

#[wasm_bindgen]
pub struct WebGame {
    app: App,
    buf: Buffer,
}

#[derive(Serialize)]
struct Face<'a> {
    text: &'a str,
    bg: u32,
    fg: u32,
    mark: Option<LetterState>,
    scale: u8,
    active: bool,
}

fn rgb(color: Color) -> u32 {
    if let Color::Rgb(r, g, b) = color {
        u32::from_be_bytes([0, r, g, b])
    } else {
        0
    }
}

fn face(cell: &Cell, mark: Option<LetterState>, scale: u8, active: bool) -> Face<'_> {
    Face {
        text: cell.symbol(),
        bg: rgb(cell.bg),
        fg: rgb(cell.fg),
        mark,
        scale,
        active,
    }
}

#[derive(Serialize)]
struct Frame<'a> {
    tiles: Vec<Face<'a>>,
    keys: Vec<Face<'a>>,
    date: &'a str,
    number: u32,
    offline: bool,
    completed: usize,
    outcome: Outcome,
    stats: Stats,
    win_percent: u32,
    message: String,
    panel: &'static str,
    share: String,
    shake: i16,
    next: Option<u64>,
    contrast: bool,
    reduced: bool,
}

fn decode(data: &str) -> Result<Update, JsError> {
    let update: Update =
        serde_json::from_str(data).map_err(|_| JsError::new("Invalid game response"))?;
    if update.view.rows.len() > MAX_GUESSES {
        return Err(JsError::new("Invalid board size"));
    }
    Ok(update)
}

#[wasm_bindgen]
impl WebGame {
    #[wasm_bindgen(constructor)]
    pub fn new(data: &str, contrast: bool, reduced: bool) -> Result<WebGame, JsError> {
        let mut app = App::new(decode(data)?.view);
        app.settings.contrast = contrast;
        app.settings.reduce_motion = reduced;
        Ok(Self {
            app,
            buf: Buffer::empty(Rect::new(0, 0, 10, 9)),
        })
    }

    /// The caller sends a request only for a complete submission.
    pub fn press(&mut self, input: &str, now: f64) -> Result<Option<String>, JsError> {
        self.app.advance(now as u64);
        let key = match input {
            "Enter" => Some(Key::Enter),
            "Backspace" | "Delete" => Some(Key::Backspace),
            "Escape" => Some(Key::Escape),
            "Stats" => Some(Key::Stats),
            "Settings" => Some(Key::Settings),
            "Help" => Some(Key::Help),
            // Browser sharing is handled by the explicit clipboard button.
            "#" => None,
            _ if input.len() == 1 => input.chars().next().and_then(Key::from_char),
            _ => None,
        };
        if let Some(key) = key
            && let Action::Submit(turn) = self.app.key(key)
        {
            return Ok(Some(serde_json::to_string(&turn)?));
        }
        Ok(None)
    }

    pub fn receive(&mut self, data: &str, now: f64) -> Result<(), JsError> {
        self.app.advance(now as u64);
        self.app.apply(decode(data)?);
        Ok(())
    }

    pub fn failed(&mut self, message: &str, now: f64) {
        self.app.advance(now as u64);
        self.app.reject(message);
    }

    pub fn frame(&mut self, now: f64) -> Result<String, JsError> {
        self.app.advance(now as u64);
        self.buf.reset();
        Board::compact(&self.app).render(Rect::new(0, 0, 5, 6), &mut self.buf);
        Keyboard::compact(&self.app).render(Rect::new(0, 6, 10, 3), &mut self.buf);
        let mut tiles = Vec::with_capacity(MAX_GUESSES * WORD_LENGTH);
        for row in 0..MAX_GUESSES {
            for column in 0..WORD_LENGTH {
                let tile = self.app.tile(row, column);
                tiles.push(face(
                    &self.buf[(column as u16, row as u16)],
                    tile.state,
                    tile.scale,
                    tile.active,
                ));
            }
        }
        let evidence = self.app.keyboard();
        let mut keys = Vec::with_capacity(28);
        for (row, labels) in KEY_ROWS.iter().enumerate() {
            for (column, letter) in labels.bytes().enumerate() {
                let mark = letter
                    .is_ascii_uppercase()
                    .then(|| evidence[usize::from(letter - b'A')])
                    .flatten();
                keys.push(face(
                    &self.buf[(column as u16, 6 + row as u16)],
                    mark,
                    100,
                    false,
                ));
            }
        }
        let view = &self.app.view;
        let outcome = if self.app.finished() {
            view.outcome
        } else {
            Outcome::Playing
        };
        Ok(serde_json::to_string(&Frame {
            tiles,
            keys,
            date: &view.date,
            number: view.number,
            offline: view.offline,
            completed: view.rows.len(),
            outcome,
            stats: view.stats,
            win_percent: view.stats.win_percent(),
            message: self.app.message(),
            panel: match self.app.panel {
                Panel::Game => "game",
                Panel::Stats => "stats",
                Panel::Help => "help",
                Panel::Settings => "settings",
                Panel::Share => "share",
            },
            share: self.app.share(),
            shake: self.app.shake(),
            next: self.app.next_frame(),
            contrast: self.app.settings.contrast,
            reduced: self.app.settings.reduce_motion,
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordle_core::{Game, Submission};

    fn json(game: Game) -> String {
        serde_json::to_string(&Update {
            view: game.into_snapshot("2026-12-24".into(), 2014, false, Stats::default()),
            error: None,
        })
        .unwrap()
    }

    #[test]
    fn wasm_bridge_sends_only_completed_rows_and_renders_the_same_letters() {
        let mut browser = WebGame::new(&json(Game::new("apple").unwrap()), false, false).unwrap();
        for ch in ["a", "l", "l", "e", "y"] {
            assert!(browser.press(ch, 1.0).unwrap().is_none());
        }
        let request = browser.press("Enter", 2.0).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Submission>(&request).unwrap().word,
            "ALLEY"
        );
        let mut game = Game::new("apple").unwrap();
        game.submit("alley").unwrap();
        browser.receive(&json(game), 50.0).unwrap();
        let frame: serde_json::Value =
            serde_json::from_str(&browser.frame(1000.0).unwrap()).unwrap();
        assert_eq!(frame["tiles"][0]["mark"], "correct");
        assert_eq!(frame["tiles"][1]["mark"], "present");
        assert_eq!(frame["tiles"][2]["mark"], "absent");
        assert_eq!(frame["keys"][10]["text"], "A");
        assert_eq!(frame["keys"][10]["bg"], frame["tiles"][0]["bg"]);
        assert_eq!(frame["tiles"].as_array().unwrap().len(), 30);
        assert!(frame["next"].is_null());
    }
}
