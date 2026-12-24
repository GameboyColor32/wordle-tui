use ratatui::{buffer::Buffer, layout::Rect, widgets::Widget};
use wordle_app::{Action, App, Board, Key, Keyboard, Panel, Screen, theme};
use wordle_core::{Game, LetterState, Snapshot, Stats, Update};

fn after(words: &[&str]) -> Snapshot {
    let mut game = Game::new("apple").unwrap();
    for word in words {
        game.submit(word).unwrap();
    }
    let mut stats = Stats::default();
    stats.record(&game);
    game.into_snapshot("2026-12-24".into(), 2014, false, stats)
}

fn type_word(app: &mut App, word: &str) {
    for ch in word.chars() {
        app.key(Key::from_char(ch).unwrap());
    }
}

#[test]
fn feedback_follows_the_flip_and_keys_never_downgrade() {
    let mut app = App::new(after(&[]));
    type_word(&mut app, "alley");
    let Action::Submit(turn) = app.key(Key::Enter) else {
        panic!("no submission")
    };
    assert_eq!(turn.word, "ALLEY");
    assert_eq!(turn.row, 0);
    app.apply(Update {
        view: after(&["alley"]),
        error: None,
    });
    assert!(app.revealing());
    assert_eq!(app.tile(0, 0).state, None);
    assert_eq!(app.keyboard(), [None; 26]);
    app.advance(150);
    assert_eq!(app.tile(0, 0).scale, 0);
    assert_eq!(app.tile(0, 1).state, None);
    app.advance(200);
    assert_eq!(app.tile(0, 0).state, Some(LetterState::Correct));
    assert_eq!(app.tile(0, 4).state, None);
    app.advance(900);
    assert_eq!(app.next_frame(), None);
    assert_eq!(
        app.keyboard()[usize::from(b'L' - b'A')],
        Some(LetterState::Present)
    );
    assert_eq!(
        app.keyboard()[usize::from(b'Y' - b'A')],
        Some(LetterState::Absent)
    );
}

#[test]
fn terminal_flips_compress_then_turn_edge_on_and_fast_typing_starts_the_next_row() {
    let mut app = App::new(after(&[]));
    type_word(&mut app, "alley");
    app.key(Key::Enter);
    app.apply(Update {
        view: after(&["alley"]),
        error: None,
    });
    let phase = |app: &App| {
        let area = Rect::new(0, 0, 29, 18);
        let mut buf = Buffer::empty(area);
        Board {
            app,
            tile_width: 5,
            tile_height: 3,
            column_gap: 1,
            row_gap: 0,
        }
        .render(area, &mut buf);
        (
            buf[(0, 0)].symbol().to_string(),
            buf[(2, 1)].symbol().to_string(),
        )
    };
    assert_eq!(phase(&app), ("╭".into(), "A".into()));
    app.advance(100);
    assert_eq!(phase(&app), (" ".into(), "A".into()));
    app.advance(150);
    assert_eq!(phase(&app), (" ".into(), "━".into()));
    assert!(matches!(app.key(Key::Enter), Action::None));
    assert!(app.revealing());
    type_word(&mut app, "crane");
    assert_eq!(app.tile(0, 4).state, Some(LetterState::Absent));
    let Action::Submit(turn) = app.key(Key::Enter) else {
        panic!("no submission")
    };
    assert_eq!(turn.word, "CRANE");
    assert_eq!(turn.row, 1);
}

#[test]
fn invalid_shakes_keep_the_draft_and_motion_can_be_disabled() {
    let mut app = App::new(after(&[]));
    type_word(&mut app, "ab");
    assert!(matches!(app.key(Key::Enter), Action::None));
    app.advance(65);
    assert_ne!(app.shake(), 0);
    app.advance(350);
    assert!(app.next_frame().unwrap() > 1000);
    assert_eq!(app.tile(0, 1).letter, Some('B'));
    app.key(Key::Backspace);
    assert_eq!(app.next_frame(), None);
    app.key(Key::Motion);
    type_word(&mut app, "pple");
    app.key(Key::Enter);
    app.apply(Update {
        view: after(&["apple"]),
        error: None,
    });
    assert!(app.finished());
    assert_eq!(app.next_frame(), None);
    assert!(!app.share().contains("APPLE"));
}

#[test]
fn board_and_keyboard_render_ratatui_cells_with_matching_colors() {
    let app = App::new(after(&["alley"]));
    let rect = Rect::new(0, 0, 10, 9);
    let mut buf = Buffer::empty(rect);
    Board::compact(&app).render(Rect::new(0, 0, 5, 6), &mut buf);
    Keyboard::compact(&app).render(Rect::new(0, 6, 10, 3), &mut buf);
    assert_eq!(buf[(0, 0)].symbol(), "A");
    assert_eq!(buf[(0, 0)].bg, theme::mark(LetterState::Correct, false));
    assert_eq!(buf[(1, 0)].bg, theme::mark(LetterState::Present, false));
    assert_eq!(buf[(2, 0)].bg, theme::mark(LetterState::Absent, false));
    assert_eq!(buf[(0, 7)].bg, buf[(0, 0)].bg);
}

#[test]
fn resize_and_panel_boundaries() {
    let mut app = App::new(after(&["alley", "apple"]));
    for size in [
        (0, 0),
        (1, 1),
        (31, 13),
        (32, 14),
        (32, 19),
        (39, 23),
        (80, 24),
        (42, 27),
        (43, 28),
        (50, 32),
        (40, 33),
        (54, 46),
        (120, 50),
    ] {
        let area = Rect::new(2, 1, size.0, size.1);
        for panel in [
            Panel::Game,
            Panel::Stats,
            Panel::Settings,
            Panel::Share,
            Panel::Help,
        ] {
            app.panel = panel;
            let mut buf = Buffer::empty(area);
            Screen(&app).render(area, &mut buf);
            if size == (80, 24) && panel == Panel::Game {
                let text: String = buf.content.iter().map(|c| c.symbol()).collect();
                assert!(text.contains("QUACKWORD") && text.contains("Solved in 2/6"));
            }
        }
    }
}

#[test]
fn q_is_a_letter_and_panels_never_submit() {
    let mut app = App::new(after(&[]));
    type_word(&mut app, "quack");
    app.key(Key::Stats);
    assert!(matches!(app.key(Key::Enter), Action::None));
    assert_eq!(app.panel, Panel::Game);
    assert!(matches!(app.key(Key::Enter), Action::Submit(_)));
    assert!(matches!(app.key(Key::Enter), Action::None));
    assert!(matches!(app.key(Key::Quit), Action::Quit));
}
