mod handler;
mod host;
mod input;
mod terminal;

use crate::{limit::SshAdmission, listener, service::Service};
use anyhow::Result;
use russh::{MethodKind, MethodSet, keys::HashAlg, server};
use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};

pub fn public_key(data: &Path) -> Result<String> {
    Ok(host::load(data)?.public_key().to_openssh()?)
}

pub async fn serve(
    service: Arc<Service>,
    data: &Path,
    address: SocketAddr,
    max_sessions: usize,
) -> Result<()> {
    // NO_COLOR in the daemon's environment concerns its own terminal.
    // Remote players each get the full palette and their own display settings.
    crossterm::style::force_color_output(true);
    let key = host::load(data)?;
    let mut config = server::Config::default();
    config.methods = MethodSet::from(&[MethodKind::PublicKey][..]);
    config.keys.push(key);
    config.nodelay = true;
    config.max_auth_attempts = 6;
    config.auth_rejection_time = Duration::from_millis(250);
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.max_channels = 1;
    config.window_size = 65536;
    config.maximum_packet_size = 16384;
    config.channel_buffer_size = 32;
    config.event_buffer_size = 8;
    config.inactivity_timeout = Some(Duration::from_secs(16 * 60));
    let config = Arc::new(config);
    let listener = TcpListener::bind(address).await?;
    eprintln!(
        "SSH listening on {} ({})",
        listener.local_addr()?,
        config.keys[0].public_key().fingerprint(HashAlg::Sha256)
    );
    let mut admission = SshAdmission::new(max_sessions);
    listener::run(listener, move |socket, address, shutdown| {
        let permits = admission.admit(address)?;
        let config = config.clone();
        let service = service.clone();
        Some(async move {
            let _permits = permits;
            // Do not log untrusted client strings, guesses or network addresses.
            let _ = connect(socket, config, service, shutdown).await;
        })
    })
    .await
}

async fn connect(
    stream: TcpStream,
    config: Arc<server::Config>,
    service: Arc<Service>,
    mut shutdown: listener::Shutdown,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let (sender, ready) = oneshot::channel();
    // Poll the protocol future ourselves. Dropping it closes the TCP socket
    // and guarantees no detached worker survives handshake/session timeouts.
    let (_, session) = tokio::select! {
        _ = shutdown.changed() => return Ok(()),
        result = timeout(Duration::from_secs(8),
            server::start_stream(config, stream, handler::Handler::new(sender))) => result??,
    };
    tokio::pin!(session);
    let console = tokio::select! {
        _ = shutdown.changed() => return Ok(()),
        result = &mut session => return result,
        ready = timeout(Duration::from_secs(18), ready) => ready??,
    };
    tokio::select! {
        result = &mut session => result,
        result = console.run(service, shutdown) => {
            // Let russh flush the exit status and terminal restoration sequence.
            let _ = timeout(Duration::from_secs(2), &mut session).await;
            result
        }
    }
}
