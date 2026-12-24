use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, BorderType, Borders, Widget},
};
use wordle_core::{LetterState, Outcome};

use crate::{App, Board, Keyboard, Panel, theme::*};

pub const MIN_WIDTH: u16 = 32;
pub const MIN_HEIGHT: u16 = 14;

pub struct Screen<'a>(pub &'a App);

fn label(buf: &mut Buffer, area: Rect, y: u16, text: &str, color: Color, bold: bool) {
    if y >= area.bottom() || area.width == 0 {
        return;
    }
    let mut style = Style::default().fg(color);
    if bold {
        style = style.add_modifier(Modifier::BOLD);
    }
    Line::styled(text, style)
        .centered()
        .render(Rect::new(area.x, y, area.width, 1), buf);
}

impl Widget for Screen<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        buf.set_style(area, Style::default().fg(TEXT).bg(BASE));
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            label(
                buf,
                area,
                area.y + area.height / 2,
                "Resize to 32 × 14",
                GOLD,
                true,
            );
            return;
        }
        let app = self.0;
        if app.panel != Panel::Game {
            panel(buf, area, app);
            return;
        }

        let (height, row_gap) = match area.height {
            46.. => (5, 1),
            33.. => (3, 1),
            24.. => (3, 0),
            19.. => (1, 1),
            _ => (1, 0),
        };
        let width = match (height, area.width) {
            (5, 53..) => 9,
            (3.., 43..) => 7,
            _ => 5,
        };
        let board = Board {
            app,
            tile_width: width,
            tile_height: height,
            row_gap,
            column_gap: 1,
        };
        let extra = area.height - board.height() - 6;
        let roomy = extra >= 4;
        let key_gap = u16::from(extra >= 7);
        let occupied = board.height() + 6 + u16::from(roomy) * 3 + key_gap * 2;
        let pad = (area.height - occupied) / 2;
        let top = area.y + pad;
        let header = if roomy {
            "Q U A C K W O R D".to_string()
        } else {
            format!(
                "QUACKWORD  ·  #{}{}",
                app.view.number,
                if app.view.offline {
                    "  ·  Offline"
                } else {
                    ""
                }
            )
        };
        label(buf, area, top, &header, ACCENT, true);
        let mut y = top + 1;
        if roomy {
            let mode = if app.view.offline { "Offline" } else { "Daily" };
            label(
                buf,
                area,
                y,
                &format!("{mode} #{}  ·  {}", app.view.number, app.view.date),
                SUBTLE,
                false,
            );
            y += 2;
        }
        let x = area.x + (area.width - board.width()) / 2;
        let shifted = x
            .saturating_add_signed(app.shake())
            .clamp(area.x, area.right() - board.width());
        let rect = Rect::new(shifted, y, board.width(), board.height());
        board.render(rect, buf);
        y = rect.bottom();

        let message = app.message();
        if message.is_empty() && !app.revealing() {
            label(
                buf,
                area,
                y,
                &format!("Guess {} of 6", app.view.rows.len() + 1),
                SUBTLE,
                false,
            );
        } else {
            let color = if app.view.outcome == Outcome::Won {
                ACCENT
            } else {
                GOLD
            };
            label(buf, area, y, &message, color, true);
        }
        y += 1;
        let keyboard = Keyboard {
            app,
            key_width: if area.width >= 39 { 3 } else { 2 },
            gap: 1,
            row_gap: key_gap,
        };
        keyboard.render(Rect::new(area.x, y, area.width, 3 + key_gap * 2), buf);
        y += 3 + key_gap * 2 + u16::from(roomy);
        let hints = match (app.finished(), area.width) {
            (true, 43..) => "Tab Stats   # Share   ? Help   Esc Quit",
            (true, _) => "Tab Stats   # Share   Esc Quit",
            (_, 50..) => "? Help   Tab Stats   / Settings   Esc Quit",
            _ => "? Help  Tab Stats  / Set  Esc",
        };
        label(buf, area, y, hints, SUBTLE, false);
    }
}

fn panel(buf: &mut Buffer, area: Rect, app: &App) {
    let width = area.width.min(48);
    let height = area.height.min(18);
    let card = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(TILE).fg(LINE))
        .render(card, buf);
    let inner = Rect::new(card.x + 1, card.y + 1, width - 2, height - 2);
    let title = match app.panel {
        Panel::Stats => "STATISTICS",
        Panel::Settings => "SETTINGS",
        Panel::Help => "HOW TO PLAY",
        Panel::Share => "SHARE YOUR SCORE",
        Panel::Game => return,
    };
    let top = inner.y + (inner.height - 12) / 2;
    label(buf, inner, top, title, ACCENT, true);
    match app.panel {
        Panel::Stats => {
            let stats = app.view.stats;
            label(
                buf,
                inner,
                top + 1,
                "Played  Win %  Streak  Best",
                SUBTLE,
                false,
            );
            let line = format!(
                "{:^6}  {:^5}  {:^6}  {:^4}",
                stats.played,
                stats.win_percent(),
                stats.streak,
                stats.best
            );
            label(buf, inner, top + 2, &line, TEXT, true);
            label(buf, inner, top + 4, "Guess distribution", TEXT, true);
            let max = stats.distribution.into_iter().max().unwrap_or(1).max(1);
            let space = inner.width - 12;
            for (row, count) in stats.distribution.into_iter().enumerate() {
                let amount =
                    (u64::from(space) * u64::from(count)).div_ceil(u64::from(max)) as usize;
                let bar = format!(
                    "{}  {}{} {count}",
                    row + 1,
                    "█".repeat(amount),
                    "─".repeat(space as usize - amount)
                );
                let color = if app.view.outcome == Outcome::Won && row + 1 == app.view.rows.len() {
                    ACCENT
                } else {
                    SUBTLE
                };
                label(buf, inner, top + 5 + row as u16, &bar, color, false);
            }
        }
        Panel::Help => {
            label(
                buf,
                inner,
                top + 2,
                "Find the five-letter word",
                TEXT,
                false,
            );
            label(buf, inner, top + 3, "in six guesses.", TEXT, false);
            for (n, (state, text)) in [
                (LetterState::Correct, "+  Right letter and spot"),
                (LetterState::Present, "~  Right letter, wrong spot"),
                (LetterState::Absent, "-  No more of this letter"),
            ]
            .iter()
            .enumerate()
            {
                let y = top + 5 + n as u16;
                let band = Rect::new(inner.x + 1, y, inner.width - 2, 1);
                buf.set_style(
                    band,
                    Style::default().bg(mark(*state, app.settings.contrast)),
                );
                label(buf, band, y, text, TEXT, true);
            }
            label(
                buf,
                inner,
                top + 9,
                "Enter submits  ·  ⌫ deletes",
                SUBTLE,
                false,
            );
            label(
                buf,
                inner,
                top + 10,
                "New puzzle at 00:00 UTC",
                SUBTLE,
                false,
            );
        }
        Panel::Settings => {
            let toggle = |on| if on { "ON " } else { "OFF" };
            label(
                buf,
                inner,
                top + 3,
                &format!("1  High contrast    {}", toggle(app.settings.contrast)),
                TEXT,
                true,
            );
            label(
                buf,
                inner,
                top + 5,
                &format!("2  Reduce motion    {}", toggle(app.settings.reduce_motion)),
                TEXT,
                true,
            );
            label(buf, inner, top + 8, "Press 1 or 2 to toggle", SUBTLE, false);
        }
        Panel::Share => {
            for (i, line) in app.share().lines().enumerate() {
                label(buf, inner, top + 2 + i as u16, line, TEXT, i == 0);
            }
        }
        Panel::Game => (),
    }
    label(
        buf,
        inner,
        top + 11,
        "Esc or Enter to return",
        SUBTLE,
        false,
    );
}
