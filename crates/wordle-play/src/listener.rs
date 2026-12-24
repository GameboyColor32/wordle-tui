//! Shared connection lifecycle. Admission happens before spawning a task.
//! SIGTERM stops accepting connections, then gives clients time to finish.
use std::{future::Future, net::IpAddr, time::Duration};

use anyhow::Result;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::watch,
    task::JoinSet,
    time::{sleep, timeout},
};

pub type Shutdown = watch::Receiver<()>;

async fn stop() -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            _ = term.recv() => (),
            result = tokio::signal::ctrl_c() => result?,
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

pub async fn run<F>(
    listener: TcpListener,
    mut accept: impl FnMut(TcpStream, IpAddr, Shutdown) -> Option<F>,
) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let (drain, _) = watch::channel(());
    let mut tasks = JoinSet::new();
    let shutdown = stop();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            result = &mut shutdown => {
                result?;
                break;
            }
            _ = tasks.join_next(), if !tasks.is_empty() => (),
            incoming = listener.accept() => match incoming {
                Ok((socket, peer)) => {
                    if let Some(task) = accept(socket, peer.ip(), drain.subscribe()) {
                        tasks.spawn(task);
                    }
                }
                // A temporary resource shortage must not turn into a tight loop.
                Err(_) => sleep(Duration::from_millis(200)).await,
            },
        }
    }
    drop(listener);
    drop(drain);
    let _ = timeout(Duration::from_secs(6), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}
