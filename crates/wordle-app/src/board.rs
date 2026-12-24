use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Widget},
};
use wordle_core::{LetterState, MAX_GUESSES, WORD_LENGTH};

use crate::{App, Tile};

pub mod theme {
    use ratatui::style::Color::{self, Rgb};
    use wordle_core::LetterState;
    pub const BASE: Color = Rgb(15, 19, 26);
    pub const TEXT: Color = Rgb(244, 246, 242);
    pub const SUBTLE: Color = Rgb(158, 171, 190);
    pub const LINE: Color = Rgb(56, 68, 84);
    pub const TILE: Color = Rgb(25, 32, 43);
    pub const INPUT: Color = Rgb(35, 44, 58);
    pub const ACCENT: Color = Rgb(117, 230, 177);
    pub const GOLD: Color = Rgb(255, 202, 92);
    pub const KEY: Color = Rgb(54, 65, 81);
    pub const DISABLED: Color = Rgb(31, 38, 50);

    pub fn mark(state: LetterState, contrast: bool) -> Color {
        match (state, contrast) {
            (LetterState::Correct, false) => Rgb(36, 124, 82),
            (LetterState::Present, false) => Rgb(148, 103, 17),
            (LetterState::Correct, true) => Rgb(22, 105, 181),
            (LetterState::Present, true) => Rgb(188, 78, 20),
            (LetterState::Absent, _) => Rgb(63, 73, 89),
        }
    }
}

/// The browser uses a one-cell-per-tile buffer. Terminals expand the same
/// widget into boxes, with optional space between rows on taller screens.
pub struct Board<'a> {
    pub app: &'a App,
    pub tile_width: u16,
    pub tile_height: u16,
    pub row_gap: u16,
    pub column_gap: u16,
}

impl<'a> Board<'a> {
    pub fn compact(app: &'a App) -> Self {
        Self {
            app,
            tile_width: 1,
            tile_height: 1,
            row_gap: 0,
            column_gap: 0,
        }
    }

    pub fn width(&self) -> u16 {
        (self.tile_width + self.column_gap) * WORD_LENGTH as u16 - self.column_gap
    }

    pub fn height(&self) -> u16 {
        (self.tile_height + self.row_gap) * MAX_GUESSES as u16 - self.row_gap
    }
}

impl Widget for Board<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        for row in 0..MAX_GUESSES as u16 {
            for col in 0..WORD_LENGTH as u16 {
                let x = area.x + col * (self.tile_width + self.column_gap);
                let y = area.y + row * (self.tile_height + self.row_gap);
                let rect = area.intersection(Rect::new(x, y, self.tile_width, self.tile_height));
                let tile = self.app.tile(row.into(), col.into());
                draw_tile(buf, rect, tile, self.app.settings.contrast);
            }
        }
    }
}

fn draw_tile(buf: &mut Buffer, mut rect: Rect, tile: Tile, contrast: bool) {
    if rect.is_empty() {
        return;
    }
    let bg = if let Some(state) = tile.state {
        theme::mark(state, contrast)
    } else if tile.active || tile.letter.is_some() {
        theme::INPUT
    } else {
        theme::TILE
    };
    let border = match (tile.state, tile.letter, tile.active) {
        (Some(_), _, _) => bg,
        (_, Some(_), _) => theme::SUBTLE,
        (_, _, true) => theme::ACCENT,
        _ => theme::LINE,
    };
    let raster = rect.width == 1;
    let mid_x = rect.x + rect.width / 2;
    let mid_y = rect.y + rect.height / 2;
    if !raster {
        const EDGE: u8 = 34;
        if tile.scale < EDGE {
            buf.set_stringn(
                rect.x,
                mid_y,
                "━".repeat(rect.width.into()),
                rect.width.into(),
                Style::default().fg(border),
            );
            return;
        }
        // Use the entire visible range before the tile turns edge-on. This
        // gives even a three-line terminal tile a distinct one-line phase.
        let visible = u16::from(100 - EDGE);
        let inset = (u16::from(100 - tile.scale) * (rect.height / 2) + visible / 2) / visible;
        if inset > 0 && rect.height > inset * 2 {
            rect.y += inset;
            rect.height -= inset * 2;
        }
    }
    let style = Style::default()
        .bg(bg)
        .fg(theme::TEXT)
        .add_modifier(Modifier::BOLD);
    buf.set_style(rect, style);
    if !raster && tile.state.is_none() && rect.height > 1 {
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(border))
            .render(rect, buf);
    } else if !raster && rect.height == 1 && tile.state.is_none() {
        for (x, ch) in [(rect.x, '['), (rect.right() - 1, ']')] {
            buf[(x, mid_y)].set_char(ch).set_fg(border);
        }
    } else if !raster && rect.height >= 3 && tile.state.is_some() {
        // A half-block gap separates stacked, solid-colored rows at 80x24.
        for x in rect.x..rect.right() {
            buf[(x, rect.bottom() - 1)]
                .set_char('▀')
                .set_fg(bg)
                .set_bg(theme::BASE);
        }
    }
    if contrast
        && !raster
        && let Some(state) = tile.state
    {
        let symbol = match state {
            LetterState::Correct => '+',
            LetterState::Present => '~',
            LetterState::Absent => '-',
        };
        buf[(rect.right() - 1, rect.top())].set_char(symbol);
    }
    buf[(mid_x, mid_y)]
        .set_char(tile.letter.unwrap_or(' '))
        .set_style(style);
}

pub const KEY_ROWS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", ">ZXCVBNM<"];

pub struct Keyboard<'a> {
    pub app: &'a App,
    pub key_width: u16,
    pub gap: u16,
    pub row_gap: u16,
}

impl<'a> Keyboard<'a> {
    pub fn compact(app: &'a App) -> Self {
        Self {
            app,
            key_width: 1,
            gap: 0,
            row_gap: 0,
        }
    }
}

impl Widget for Keyboard<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let marks = self.app.keyboard();
        for (i, letters) in KEY_ROWS.iter().enumerate() {
            let y = area.y + i as u16 * (self.row_gap + 1);
            if y >= area.bottom() {
                break;
            }
            let step = self.key_width + self.gap;
            let width = letters.len() as u16 * step - self.gap;
            let x = area.x + area.width.saturating_sub(width) / 2;
            for (j, label) in letters.bytes().enumerate() {
                let left = x + j as u16 * step;
                let key = area.intersection(Rect::new(left, y, self.key_width, 1));
                if key.is_empty() {
                    continue;
                }
                let mark = if label.is_ascii_uppercase() {
                    marks[usize::from(label - b'A')]
                } else {
                    None
                };
                let (bg, fg) = key_colors(mark, self.app.settings.contrast);
                let style = Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD);
                buf.set_style(key, style);
                let glyph = match label {
                    b'>' => '↵',
                    b'<' => '⌫',
                    c => char::from(c),
                };
                buf[(left + key.width / 2, y)]
                    .set_char(glyph)
                    .set_style(style);
            }
        }
    }
}

fn key_colors(mark: Option<LetterState>, contrast: bool) -> (Color, Color) {
    match mark {
        None => (theme::KEY, theme::TEXT),
        Some(LetterState::Absent) => (theme::DISABLED, theme::SUBTLE),
        Some(mark) => (theme::mark(mark, contrast), theme::TEXT),
    }
}
