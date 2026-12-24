//! One validated puzzle per UTC date, shared by both server processes.
//! The first valid selection wins for the day, even after connectivity returns.
mod error;

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use time::{Date, macros::date};
use tokio::{sync::Mutex, task::spawn_blocking};
use wordle_core::{Game, Snapshot, Stats, Word};

pub use error::DailyError;

const ANSWERS: &str = include_str!("answers.txt");
const MAX_BYTES: usize = 8192;

#[derive(Clone, Copy)]
pub struct Puzzle {
    date: Date,
    solution: Word,
    offline: bool,
}

impl Puzzle {
    pub fn date(&self) -> Date {
        self.date
    }

    pub fn game(&self) -> Game {
        Game::new(self.solution.as_str()).expect("validated on selection")
    }

    pub fn view(&self, game: Game, stats: Stats) -> Snapshot {
        let number = (self.date - date!(2021 - 06 - 19)).whole_days().max(0) as u32;
        game.into_snapshot(self.date.to_string(), number, self.offline, stats)
    }

    fn fallback(date: Date) -> Self {
        let index = date
            .to_julian_day()
            .rem_euclid(ANSWERS.lines().count() as i32);
        let word = ANSWERS.lines().nth(index as usize).expect("nonempty list");
        Self {
            date,
            solution: Word::checked(word).expect("tested answer list"),
            offline: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    date: String,
    solution: String,
    offline: bool,
}

#[derive(Deserialize)]
struct RemotePuzzle {
    print_date: String,
    solution: String,
}

fn decode_remote(bytes: &[u8], date: Date) -> Option<Puzzle> {
    let record: RemotePuzzle = serde_json::from_slice(bytes).ok()?;
    if record.print_date != date.to_string() {
        return None;
    }
    Some(Puzzle {
        date,
        solution: Word::checked(&record.solution).ok()?,
        offline: false,
    })
}

async fn download(date: Date) -> Option<Puzzle> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(4))
        .build()
        .ok()?;
    let mut response = client
        .get(format!("https://www.nytimes.com/svc/wordle/v2/{date}.json"))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    decode_remote(&bytes, date)
}

pub struct Cache {
    directory: PathBuf,
    offline: bool,
    current: Mutex<Option<Puzzle>>,
}

impl Cache {
    pub fn new(directory: impl Into<PathBuf>, offline: bool) -> Self {
        Self {
            directory: directory.into(),
            offline,
            current: Mutex::new(None),
        }
    }

    pub async fn load(&self, date: Date) -> Result<Puzzle, DailyError> {
        let mut current = self.current.lock().await;
        if let Some(puzzle) = *current
            && puzzle.date == date
        {
            return Ok(puzzle);
        }
        let directory = self.directory.clone();
        let lock = spawn_blocking(move || {
            fs::create_dir_all(&directory)?;
            File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(directory.join("daily.lock"))
        })
        .await??;
        // Never block a Tokio worker waiting for the other container's fetch.
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match lock.try_lock() {
                    Ok(()) => return Ok::<(), io::Error>(()),
                    Err(fs::TryLockError::WouldBlock) => {
                        tokio::time::sleep(Duration::from_millis(80)).await
                    }
                    Err(fs::TryLockError::Error(e)) => return Err(e),
                }
            }
        })
        .await
        .map_err(|_| DailyError::Busy)??;

        let path = self.directory.join(format!("{date}.json"));
        let read_path = path.clone();
        let saved = spawn_blocking(move || read_record(&read_path, date)).await??;
        let puzzle = match saved {
            Some(puzzle) => puzzle,
            None => {
                let remote = if self.offline {
                    None
                } else {
                    download(date).await
                };
                let selected = remote.unwrap_or_else(|| Puzzle::fallback(date));
                spawn_blocking(move || {
                    // Hold the lock through atomic publication even if our caller disconnects.
                    let _lock = lock;
                    save_record(&path, selected)
                })
                .await??;
                selected
            }
        };
        *current = Some(puzzle);
        Ok(puzzle)
    }
}

fn read_record(path: &Path, date: Date) -> io::Result<Option<Puzzle>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Ok(None);
    }
    // A truncated or invalid cache entry is a miss. Do not mask filesystem errors.
    Ok(serde_json::from_slice::<Record>(&bytes)
        .ok()
        .filter(|record| record.date == date.to_string())
        .and_then(|record| {
            Some(Puzzle {
                date,
                solution: Word::checked(&record.solution).ok()?,
                offline: record.offline,
            })
        }))
}

fn save_record(path: &Path, puzzle: Puzzle) -> Result<(), DailyError> {
    let directory = path.parent().expect("cache path has a parent");
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    let bytes = serde_json::to_vec(&Record {
        date: puzzle.date.to_string(),
        solution: puzzle.solution.to_string(),
        offline: puzzle.offline,
    })?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(directory)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    const DAY: Date = date!(2026 - 12 - 24);

    #[test]
    fn fallback_is_valid_unique_and_stable() {
        let mut unique = HashSet::new();
        for answer in ANSWERS.lines() {
            assert!(unique.insert(Word::checked(answer).unwrap()));
        }
        assert!(unique.len() >= 366);
        assert_eq!(
            Puzzle::fallback(DAY).solution,
            Puzzle::fallback(DAY).solution
        );
        assert_ne!(
            Puzzle::fallback(DAY).solution,
            Puzzle::fallback(DAY.next_day().unwrap()).solution
        );
    }

    #[test]
    fn upstream_requires_matching_date_and_guessable_solution() {
        for (day, word, valid) in [
            ("2026-12-24", "apple", true),
            ("2026-12-24", "zzzzz", false),
            ("2026-12-24", "abc", false),
            ("2026-12-25", "apple", false),
        ] {
            let data = serde_json::json!({"print_date": day, "solution": word, "id": 123});
            assert_eq!(
                decode_remote(data.to_string().as_bytes(), DAY).is_some(),
                valid
            );
        }
    }

    #[tokio::test]
    async fn repairs_bad_cache_and_shares_selection_across_instances() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{DAY}.json"));
        for bad in [
            "{",
            r#"{"date":"2026-12-24","solution":"zzzzz","offline":false}"#,
        ] {
            fs::write(&path, bad).unwrap();
            let a = Cache::new(dir.path(), true);
            let b = Cache::new(dir.path(), true);
            let (left, right) = tokio::join!(a.load(DAY), b.load(DAY));
            let (left, right) = (left.unwrap(), right.unwrap());
            assert!(left.offline && right.offline);
            assert_eq!(left.solution, right.solution);
            assert_eq!(
                read_record(&path, DAY).unwrap().unwrap().solution,
                left.solution
            );
        }
        fs::write(&path, vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(read_record(&path, DAY).unwrap().is_none());
    }
}
