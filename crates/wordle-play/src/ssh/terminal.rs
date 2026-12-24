use std::{io, mem, sync::Arc, time::Duration};

use anyhow::Result;
use ratatui::{
    backend::{Backend, CrosstermBackend},
    buffer::Buffer,
    layout::Rect,
    widgets::Widget,
};
use russh::{Channel, ChannelMsg, server::Msg};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use wordle_app::{Action, App, Screen};

use super::input::Decoder;
use crate::{
    limit::Budget,
    listener,
    service::{Player, Service, until_midnight},
};

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[H";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?25h\x1b[?1049l";
const IDLE: Duration = Duration::from_secs(15 * 60);
const WRITE_LIMIT: Duration = Duration::from_secs(5);

pub fn viewport(cols: u32, rows: u32) -> Rect {
    let width = if cols == 0 { 80 } else { cols.min(140) as u16 };
    let height = if rows == 0 { 24 } else { rows.min(60) as u16 };
    Rect::new(0, 0, width, height)
}

struct Canvas {
    previous: Buffer,
    current: Buffer,
}

impl Canvas {
    fn new(area: Rect) -> Self {
        Self {
            previous: Buffer::empty(area),
            current: Buffer::empty(area),
        }
    }

    fn draw(&mut self, app: &App) -> io::Result<Vec<u8>> {
        self.current.reset();
        Screen(app).render(self.current.area, &mut self.current);
        let mut changes = self.previous.diff_iter(&self.current).peekable();
        let mut bytes = Vec::new();
        if changes.peek().is_some() {
            CrosstermBackend::new(&mut bytes).draw(changes)?;
        }
        mem::swap(&mut self.current, &mut self.previous);
        Ok(bytes)
    }
}

pub struct Console {
    pub channel: Channel<Msg>,
    pub player: Player,
    pub area: Rect,
}

impl Console {
    pub async fn run(
        mut self,
        service: Arc<Service>,
        mut shutdown: listener::Shutdown,
    ) -> Result<()> {
        timeout(WRITE_LIMIT, self.channel.data_bytes(ENTER)).await??;
        let result = tokio::select! {
            _ = shutdown.changed() => Ok(()),
            _ = sleep(Duration::from_secs(3600)) => Ok(()),
            result = self.interact(&service) => result,
        };
        let _ = timeout(WRITE_LIMIT, async {
            self.channel.data_bytes(LEAVE).await?;
            if result.is_err() {
                self.channel
                    .data_bytes(&b"Game unavailable. Please reconnect.\r\n"[..])
                    .await?;
            }
            self.channel.exit_status(u32::from(result.is_err())).await?;
            self.channel.eof().await?;
            self.channel.close().await
        })
        .await;
        result
    }

    async fn interact(&mut self, service: &Service) -> Result<()> {
        let mut app = App::new(service.update(self.player, None).await?.view);
        let mut canvas = Canvas::new(self.area);
        let mut input = Decoder::default();
        let mut budget = Budget::new(256, 64.0);
        let mut resizes = Budget::new(40, 15.0);
        let start = Instant::now();
        let mut last_input = start;
        let mut rollover = start + until_midnight();
        let mut dirty = true;
        loop {
            let was_active = app.next_frame().is_some();
            app.advance(start.elapsed().as_millis() as u64);
            if dirty || (was_active && app.next_frame().is_none()) {
                let frame = canvas.draw(&app)?;
                if !frame.is_empty() {
                    timeout(WRITE_LIMIT, self.channel.data_bytes(frame)).await??;
                }
                dirty = false;
            }
            let frame = app.next_frame();
            let keys = tokio::select! {
                _ = sleep_until(last_input + IDLE) => break,
                _ = sleep_until(rollover) => {
                    let settings = app.settings;
                    app = App::new(service.update(self.player, None).await?.view);
                    app.settings = settings;
                    rollover = Instant::now() + until_midnight();
                    dirty = true;
                    continue;
                }
                _ = sleep(Duration::from_millis(frame.unwrap_or(0))), if frame.is_some() => {
                    dirty = true;
                    continue;
                }
                _ = sleep(Duration::from_millis(55)), if input.escape_pending() => {
                    input.flush_escape().into_iter().collect()
                }
                message = self.channel.wait() => match message {
                    Some(ChannelMsg::Data { data }) => {
                        if data.len() > 256 || !budget.take(data.len() as u32 + 1) { break; }
                        last_input = Instant::now();
                        input.feed(&data)
                    }
                    Some(ChannelMsg::WindowChange { col_width, row_height, .. }) => {
                        if !resizes.take(1) { break; }
                        let area = viewport(col_width, row_height);
                        if area != self.area {
                            self.area = area;
                            canvas = Canvas::new(area);
                            timeout(WRITE_LIMIT, self.channel.data_bytes(&b"\x1b[2J"[..])).await??;
                            dirty = true;
                        }
                        continue;
                    }
                    Some(ChannelMsg::Eof | ChannelMsg::Close) | None => break,
                    _ => continue,
                },
            };
            for key in keys {
                app.advance(start.elapsed().as_millis() as u64);
                match app.key(key) {
                    Action::None => (),
                    Action::Quit => return Ok(()),
                    Action::Submit(turn) => {
                        let changed = service.update(self.player, Some(turn)).await?;
                        app.advance(start.elapsed().as_millis() as u64);
                        app.apply(changed);
                    }
                }
                dirty = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordle_app::Key;
    #[test]
    fn sizes_are_bounded_and_frames_send_only_changes() {
        assert_eq!(viewport(u32::MAX, u32::MAX), Rect::new(0, 0, 140, 60));
        let mut canvas = Canvas::new(viewport(0, 0));
        let mut app = App::new(Default::default());
        let first = canvas.draw(&app).unwrap();
        assert!(!first.is_empty());
        assert!(canvas.draw(&app).unwrap().is_empty());
        app.key(Key::Letter('A'));
        let diff = canvas.draw(&app).unwrap();
        assert!(diff.contains(&b'A') && diff.len() < first.len() / 4);
    }
}
