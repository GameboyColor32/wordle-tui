use std::{
    io::{self, IsTerminal},
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use wordle_app::{Action, App, Key, Screen};

use crate::service::{Player, Service, until_midnight};

pub async fn play(service: &Service) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "use an interactive terminal (docker compose run --rm play)"
    );
    let player = Player::local();
    let mut app = App::new(service.update(player, None).await?.view);
    // In a monochrome terminal the +, ~, - marks carry the same information.
    app.settings.contrast = crossterm::style::Colored::ansi_color_disabled();
    let mut terminal = ratatui::try_init()?;
    let result = run(&mut terminal, &mut app, service, player).await;
    ratatui::try_restore()?;
    result
}

async fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    service: &Service,
    player: Player,
) -> Result<()> {
    let start = Instant::now();
    let mut rollover = start + until_midnight();
    loop {
        if Instant::now() >= rollover {
            let settings = app.settings;
            *app = App::new(service.update(player, None).await?.view);
            app.settings = settings;
            rollover = Instant::now() + until_midnight();
        }
        app.advance(start.elapsed().as_millis() as u64);
        terminal.draw(|frame| frame.render_widget(Screen(app), frame.area()))?;
        let until_reset = rollover.saturating_duration_since(Instant::now());
        let wait = app
            .next_frame()
            .map_or(until_reset, |ms| Duration::from_millis(ms).min(until_reset));
        if !event::poll(wait)? {
            continue;
        }
        let Event::Key(event) = event::read()? else {
            continue;
        };
        let Some(key) = translate(event) else {
            continue;
        };
        app.advance(start.elapsed().as_millis() as u64);
        match app.key(key) {
            Action::Quit => break,
            Action::Submit(input) => {
                let update = service.update(player, Some(input)).await?;
                app.advance(start.elapsed().as_millis() as u64);
                app.apply(update);
            }
            Action::None => (),
        }
    }
    Ok(())
}

fn translate(event: KeyEvent) -> Option<Key> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        return matches!(event.code, KeyCode::Char('c' | 'd')).then_some(Key::Quit);
    }
    match event.code {
        KeyCode::Char(c) => Key::from_char(c),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Backspace | KeyCode::Delete => Some(Key::Backspace),
        KeyCode::Tab | KeyCode::BackTab => Some(Key::Stats),
        KeyCode::Esc => Some(Key::Escape),
        KeyCode::F(1) => Some(Key::Help),
        _ => None,
    }
}
