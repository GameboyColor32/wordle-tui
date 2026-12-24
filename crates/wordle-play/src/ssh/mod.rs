mod handler;
mod host;
mod input;
mod terminal;

use crate::{limit::SshAdmission, service::Service};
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
    loop {
        let (socket, peer) = listener.accept().await?;
        let Some(permits) = admission.admit(peer.ip()) else {
            continue;
        };
        let config = config.clone();
        let service = service.clone();
        tokio::spawn(async move {
            let _permits = permits;
            // Do not log untrusted client strings, guesses or network addresses.
            let _ = timeout(Duration::from_secs(3600), connect(socket, config, service)).await;
        });
    }
}

async fn connect(
    stream: TcpStream,
    config: Arc<server::Config>,
    service: Arc<Service>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let (sender, ready) = oneshot::channel();
    // Poll the protocol future ourselves. Dropping it closes the TCP socket
    // and guarantees no detached worker survives handshake/session timeouts.
    let (_, session) = timeout(
        Duration::from_secs(8),
        server::start_stream(config, stream, handler::Handler::new(sender)),
    )
    .await??;
    tokio::pin!(session);
    let console = tokio::select! {
        result = &mut session => return result,
        ready = timeout(Duration::from_secs(18), ready) => ready??,
    };
    tokio::select! {
        result = &mut session => result,
        result = console.run(service) => {
            // Let russh flush the exit status and terminal restoration sequence.
            let _ = timeout(Duration::from_secs(2), &mut session).await;
            result
        }
    }
}
