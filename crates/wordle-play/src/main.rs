use std::{env, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use directories::ProjectDirs;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use wordle_play::{local, service::Service, ssh, web};

fn data_path() -> Result<PathBuf> {
    env::var_os("WORDLE_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            ProjectDirs::from("io", "quacklabs", "quackword")
                .map(|dirs| dirs.data_local_dir().to_owned())
        })
        .context("set WORDLE_DATA_DIR to a writable directory")
}

fn address(default: &str) -> Result<SocketAddr> {
    env::var("WORDLE_BIND")
        .unwrap_or_else(|_| default.into())
        .parse()
        .context("invalid WORDLE_BIND address")
}

async fn check(ssh: bool) -> Result<()> {
    let addr = address(if ssh {
        "127.0.0.1:2222"
    } else {
        "127.0.0.1:8080"
    })?;
    let mut socket = TcpStream::connect(("127.0.0.1", addr.port())).await?;
    let expected = if ssh {
        "SSH-2.0-"
    } else {
        socket
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        "HTTP/1.1 200"
    };
    let mut buf = vec![0; expected.len()];
    socket.read_exact(&mut buf).await?;
    ensure!(buf == expected.as_bytes(), "unexpected service response");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let command = env::args().nth(1).unwrap_or_else(|| "play".into());
    match command.as_str() {
        "--version" | "-V" => {
            println!("wordle-play {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "--help" | "-h" => {
            println!(
                "Quackword - one daily puzzle, six guesses\n\nwordle-play [play|ssh|web|host-key|check-ssh|check-web|check-data]\n\nplay      Local Ratatui game (default)\nssh       Public-key game server on loopback port 2222\nweb       WebAssembly frontend on loopback port 8080\nhost-key  Print this server's public SSH host key"
            );
            return Ok(());
        }
        "check-data" => return Service::check(&data_path()?),
        "check-ssh" | "check-web" => {
            Service::check(&data_path()?)?;
            return tokio::time::timeout(Duration::from_secs(3), check(command == "check-ssh"))
                .await?;
        }
        "host-key" => {
            println!("{}", ssh::public_key(&data_path()?)?);
            return Ok(());
        }
        "play" | "ssh" | "web" => (),
        _ => bail!("unknown command, see wordle-play --help"),
    }
    let data = data_path()?;
    let puzzles = env::var_os("WORDLE_PUZZLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("puzzles"));
    let offline = matches!(env::var("WORDLE_OFFLINE").as_deref(), Ok("1" | "true"));
    let service = Arc::new(Service::open(&data, &puzzles, offline)?);
    if command == "play" {
        return local::play(&service).await;
    }
    if command == "web" {
        let bind = address("127.0.0.1:8080")?;
        let root = env::var_os("WORDLE_WEB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("web"));
        let origin = env::var("WORDLE_ORIGIN")
            .unwrap_or_else(|_| format!("http://localhost:{}", bind.port()));
        let ssh_port: u16 = env::var("WORDLE_SSH_PORT")
            .unwrap_or_else(|_| "2222".into())
            .parse()?;
        ensure!(ssh_port > 0, "WORDLE_SSH_PORT must be positive");
        return web::serve(service, bind, &root, &origin, ssh_port).await;
    }
    let sessions: usize = env::var("WORDLE_MAX_SESSIONS")
        .unwrap_or_else(|_| "24".into())
        .parse()?;
    ensure!(
        (1..=128).contains(&sessions),
        "WORDLE_MAX_SESSIONS must be 1..128"
    );
    let bind = address("127.0.0.1:2222")?;
    ssh::serve(service, &data, bind, sessions).await
}
