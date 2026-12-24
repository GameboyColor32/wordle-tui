use anyhow::{Context, Result, bail};
use directories::ProjectDirs;
use std::{env, path::PathBuf};
use wordle_play::{local, service::Service};

fn data_path() -> Result<PathBuf> {
    env::var_os("WORDLE_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            ProjectDirs::from("io", "quacklabs", "quackword")
                .map(|dirs| dirs.data_local_dir().to_owned())
        })
        .context("set WORDLE_DATA_DIR to a writable directory")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let command = env::args().nth(1).unwrap_or_else(|| "play".into());
    let data = data_path()?;
    let puzzles = env::var_os("WORDLE_PUZZLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("puzzles"));
    let offline = matches!(env::var("WORDLE_OFFLINE").as_deref(), Ok("1" | "true"));
    let service = Service::open(&data, &puzzles, offline)?;
    match command.as_str() {
        "play" => local::play(&service).await,
        _ => bail!("usage: wordle-play [play]"),
    }
}
