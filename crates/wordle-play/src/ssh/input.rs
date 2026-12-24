//! Only translate the key subset the game uses. Bytes from the peer are never
//! echoed. Keep parser state across SSH packets, including split arrow keys.
use wordle_app::Key;

#[derive(Default, Debug, Eq, PartialEq)]
enum State {
    #[default]
    Text,
    Escape,
    Sequence,
    ControlString,
}

#[derive(Default)]
pub struct Decoder {
    state: State,
    after_cr: bool,
}

impl Decoder {
    pub fn escape_pending(&self) -> bool {
        self.state == State::Escape
    }

    pub fn flush_escape(&mut self) -> Option<Key> {
        if self.escape_pending() {
            self.state = State::Text;
            Some(Key::Escape)
        } else {
            None
        }
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<Key> {
        let mut keys = Vec::new();
        for &byte in data {
            let after_cr = std::mem::replace(&mut self.after_cr, byte == b'\r');
            if matches!(byte, 3 | 4) {
                keys.push(Key::Quit);
                break;
            }
            match self.state {
                State::Text => (),
                State::Escape => {
                    self.state = match byte {
                        b'[' | b'O' => State::Sequence,
                        b']' | b'P' => State::ControlString,
                        _ => State::Text,
                    };
                    continue;
                }
                State::Sequence => {
                    if (0x40..=0x7e).contains(&byte) {
                        self.state = State::Text;
                    }
                    continue;
                }
                State::ControlString => {
                    if matches!(byte, 7 | b'\\') {
                        self.state = State::Text;
                    }
                    continue;
                }
            }
            let key = match byte {
                27 => {
                    self.state = State::Escape;
                    None
                }
                b'\n' if after_cr => None,
                b'\r' | b'\n' => Some(Key::Enter),
                b'\t' => Some(Key::Stats),
                8 | 127 => Some(Key::Backspace),
                32..=126 => Key::from_char(char::from(byte)),
                _ => None,
            };
            keys.extend(key);
        }
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_sequences_are_not_typed_and_crlf_is_one_submission() {
        let mut parser = Decoder::default();
        assert!(parser.feed(b"\x1b").is_empty());
        assert!(parser.feed(b"[").is_empty());
        assert_eq!(parser.feed(b"Aq\r"), vec![Key::Letter('Q'), Key::Enter]);
        assert_eq!(
            parser.feed(b"\n\t\x7f\x1b[3~"),
            vec![Key::Stats, Key::Backspace]
        );
        parser.feed(b"\x1b");
        assert_eq!(parser.flush_escape(), Some(Key::Escape));
        assert_eq!(parser.feed(b"\x03"), vec![Key::Quit]);
    }
}
