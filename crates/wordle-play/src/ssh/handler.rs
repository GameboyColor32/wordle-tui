use super::terminal::{Console, viewport};
use crate::service::Player;
use russh::{
    Channel, ChannelId, Pty,
    server::{self, Auth, Msg, Session, VerifiedPublicKey},
};
use tokio::sync::oneshot;

pub struct Handler {
    player: Option<Player>,
    channel: Option<Channel<Msg>>,
    size: Option<ratatui::layout::Rect>,
    ready: Option<oneshot::Sender<Console>>,
}

impl Handler {
    pub fn new(ready: oneshot::Sender<Console>) -> Self {
        Self {
            player: None,
            channel: None,
            size: None,
            ready: Some(ready),
        }
    }
}

impl server::Handler for Handler {
    type Error = anyhow::Error;

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        // This callback runs only after russh has checked the signature.
        // No username, client-provided environment, or IP becomes an identity.
        self.player = Some(Player::ssh(&key.public_key.to_bytes()?));
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.player.is_some() && self.ready.is_some() && self.channel.is_none() {
            self.channel = Some(channel);
            reply.accept().await;
        }
        // Unanswered open handles are rejected by russh.
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.channel.as_ref().is_some_and(|c| c.id() == id) && self.size.is_none() {
            self.size = Some(viewport(cols, rows));
            session.channel_success(id)?;
        } else {
            session.channel_failure(id)?;
        }
        Ok(())
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let (Some(player), Some(area)) = (self.player, self.size)
            && self.channel.as_ref().is_some_and(|c| c.id() == id)
            && let (Some(channel), Some(sender)) = (self.channel.take(), self.ready.take())
        {
            session.channel_success(id)?;
            let _ = sender.send(Console {
                channel,
                player,
                area,
            });
        } else {
            session.channel_failure(id)?;
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        id: ChannelId,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // WindowChange also arrives through the bounded Channel queue.
        session.channel_success(id)?;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        _: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(id)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        _: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(id)?;
        Ok(())
    }

    async fn env_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(id)?;
        Ok(())
    }

    async fn x11_request(
        &mut self,
        id: ChannelId,
        _: bool,
        _: &str,
        _: &str,
        _: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(id)?;
        Ok(())
    }

    // Default handlers reject passwords, unsigned auth, certificates, agent
    // forwarding, direct TCP, reverse TCP and Unix socket forwarding.
}
