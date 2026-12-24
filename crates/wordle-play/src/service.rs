//! Local, SSH and HTTP all cross this boundary to submit a turn.
use std::{path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{Date, OffsetDateTime};
use tokio::sync::Mutex;
use wordle_core::{MAX_GUESSES, Outcome, Stats, Submission, Update, Word};
use wordle_daily::{Cache, Puzzle};

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Player([u8; 32]);

impl Player {
    pub fn local() -> Self {
        Self::new(b"local", b"")
    }
    pub fn browser(token: &[u8; 32]) -> Self {
        Self::new(b"browser", token)
    }
    pub fn ssh(encoded_key: &[u8]) -> Self {
        Self::new(b"ssh", encoded_key)
    }

    fn new(namespace: &[u8], identity: &[u8]) -> Self {
        Self(
            Sha256::new()
                .chain_update(namespace)
                .chain_update([0])
                .chain_update(identity)
                .finalize()
                .into(),
        )
    }
}

/// One small row per active player, regardless of how many days they play.
#[derive(Default, Deserialize, Serialize)]
struct Profile {
    day: i32,
    guesses: Vec<Word>,
    finished: Option<i32>,
    stats: Stats,
}

pub struct Service {
    daily: Cache,
    database: Arc<Mutex<Connection>>,
}

const DATABASE: &str = "players.sqlite3";

pub(crate) fn until_midnight() -> Duration {
    let now = OffsetDateTime::now_utc();
    let tomorrow = now.date().next_day().expect("current date within calendar");
    (tomorrow.midnight().assume_utc() - now).unsigned_abs()
}

impl Service {
    /// A read-only probe. It must not create an empty store when a mount is missing.
    pub fn check(data: &Path) -> Result<()> {
        let path = data.canonicalize()?.join(DATABASE);
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_secs(1))?;
        db.query_row("SELECT 1 FROM players LIMIT 1", [], |_| Ok(()))
            .optional()?;
        Ok(())
    }

    pub fn open(data: &Path, puzzles: &Path, offline: bool) -> Result<Self> {
        use rusqlite::{OpenFlags, config::DbConfig};
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(data)?;
        let path = data.canonicalize()?.join(DATABASE);
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .context("open player database")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        db.busy_timeout(Duration::from_secs(2))?;
        // One connection, short transactions, no daemon or persistent WAL.
        db.execute_batch(
            "
            PRAGMA trusted_schema = OFF;
            PRAGMA temp_store = MEMORY;
            PRAGMA cache_size = -1024;
            PRAGMA synchronous = FULL;
            PRAGMA max_page_count = 16384;
            CREATE TABLE IF NOT EXISTS players (
                player BLOB NOT NULL PRIMARY KEY CHECK(length(player) = 32),
                profile TEXT NOT NULL CHECK(length(profile) <= 512)
            ) STRICT, WITHOUT ROWID;
        ",
        )?;
        Ok(Self {
            daily: Cache::new(puzzles, offline),
            database: Arc::new(Mutex::new(db)),
        })
    }

    pub async fn update(&self, player: Player, input: Option<Submission>) -> Result<Update> {
        self.on_date(player, input, OffsetDateTime::now_utc().date())
            .await
    }

    async fn on_date(
        &self,
        player: Player,
        input: Option<Submission>,
        date: Date,
    ) -> Result<Update> {
        let puzzle = self.daily.load(date).await?;
        // Wait asynchronously for the single connection, then move it to the
        // blocking pool so SQLite never stalls the terminal or network tasks.
        let mut connection = self.database.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || turn(&mut connection, player, puzzle, input))
            .await
            .context("player store worker")?
    }
}

fn turn(
    db: &mut Connection,
    key: Player,
    puzzle: Puzzle,
    input: Option<Submission>,
) -> Result<Update> {
    let behavior = if input.is_some() {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db.transaction_with_behavior(behavior)?;
    let saved: Option<String> = tx
        .query_row(
            "SELECT profile FROM players WHERE player = ?1",
            [key.0.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    let mut profile = saved
        .as_deref()
        .map(serde_json::from_str::<Profile>)
        .transpose()?
        .unwrap_or_default();
    let today = puzzle.date().to_julian_day();
    ensure!(profile.day <= today, "clock moved backwards");
    if profile.day != today {
        profile.day = today;
        profile.guesses.clear();
        if profile.finished != Some(today - 1) {
            profile.stats.streak = 0;
        }
    }

    let mut game = puzzle.game();
    ensure!(profile.guesses.len() <= MAX_GUESSES, "invalid saved board");
    for word in &profile.guesses {
        game.submit(word.as_str())?;
    }

    let mut error = None;
    if let Some(submission) = input {
        if submission.date != puzzle.date().to_string() {
            error = Some("A new puzzle is ready".into());
        } else if submission.row != game.rows().len() {
            error = Some("Board updated in another session".into());
        } else if profile.finished == Some(today) {
            error = Some("Today's game is over".into());
        } else if let Err(problem) = game.submit(&submission.word) {
            error = Some(problem.to_string());
        } else {
            profile
                .guesses
                .push(game.rows().last().expect("accepted guess").word);
            if game.outcome() != Outcome::Playing {
                profile.stats.record(&game);
                profile.finished = Some(today);
            }
            tx.execute(
                "INSERT INTO players (player, profile) VALUES (?1, ?2)
                ON CONFLICT(player) DO UPDATE SET profile = excluded.profile",
                params![key.0.as_slice(), serde_json::to_string(&profile)?],
            )?;
        }
    }
    tx.commit()?;
    Ok(Update {
        view: puzzle.view(game, profile.stats),
        error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;
    const DAY: Date = date!(2026 - 12 - 24);

    fn fixture(path: &Path) -> Service {
        for offset in 0..6 {
            let date = DAY + time::Duration::days(offset);
            let record = serde_json::json!({"date": date.to_string(), "solution": "apple", "offline": false});
            std::fs::write(path.join(format!("{date}.json")), record.to_string()).unwrap();
        }
        Service::open(path, path, true).unwrap()
    }

    fn submission(day: Date, row: usize, word: &str) -> Option<Submission> {
        Some(Submission {
            date: day.to_string(),
            row,
            word: word.into(),
        })
    }

    #[test]
    fn probe_does_not_create_the_database() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Service::check(dir.path()).is_err());
        assert!(!dir.path().join(DATABASE).exists());
        let _db = fixture(dir.path());
        Service::check(dir.path()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                dir.path()
                    .join(DATABASE)
                    .metadata()
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[tokio::test]
    async fn resumes_after_restart_and_retries_only_count_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = fixture(dir.path());
        let me = Player::ssh(b"key");
        let guess = || db.on_date(me, submission(DAY, 0, "alley"), DAY);
        let (a, b) = tokio::join!(guess(), guess());
        assert_ne!(a.unwrap().error.is_some(), b.unwrap().error.is_some());
        drop(db);
        let db = fixture(dir.path());
        let saved = db.on_date(me, None, DAY).await.unwrap();
        assert_eq!(saved.view.rows.len(), 1);
        let win = db
            .on_date(me, submission(DAY, 1, "apple"), DAY)
            .await
            .unwrap();
        assert_eq!(win.view.stats.distribution, [0, 1, 0, 0, 0, 0]);
        let retry = db
            .on_date(me, submission(DAY, 1, "apple"), DAY)
            .await
            .unwrap();
        assert_eq!(retry.view, win.view);
        assert!(retry.error.is_some());
        let other = db
            .on_date(Player::browser(&[1; 32]), None, DAY)
            .await
            .unwrap();
        assert_eq!(other.view.stats.played, 0);
        assert!(other.view.rows.is_empty());
    }

    #[tokio::test]
    async fn streaks_break_on_missed_or_unfinished_days_and_rollover_is_safe() {
        let dir = tempfile::tempdir().unwrap();
        let db = fixture(dir.path());
        let me = Player::local();
        for (i, streak) in [(0, 1), (1, 2), (3, 1), (4, 1), (5, 1)] {
            let today = DAY + time::Duration::days(i);
            let word = if i == 4 { "alley" } else { "apple" };
            let state = db
                .on_date(me, submission(today, 0, word), today)
                .await
                .unwrap();
            assert_eq!(state.view.stats.streak, streak);
            if i == 5 {
                assert_eq!(state.view.stats.best, 2);
                assert_eq!(state.view.stats.played, 4);
            }
        }
        let tomorrow = DAY + time::Duration::days(6);
        let rolled = db
            .on_date(me, submission(DAY, 0, "apple"), tomorrow)
            .await
            .unwrap();
        assert!(rolled.view.rows.is_empty() && rolled.error.is_some());
    }

    #[tokio::test]
    async fn reads_and_invalid_input_create_no_profile() {
        let dir = tempfile::tempdir().unwrap();
        let db = fixture(dir.path());
        let me = Player::local();
        db.on_date(me, None, DAY).await.unwrap();
        let bad = db
            .on_date(me, submission(DAY, 0, "zzzzz"), DAY)
            .await
            .unwrap();
        assert!(bad.error.is_some());
        let count: u32 = db
            .database
            .lock()
            .await
            .query_row("SELECT COUNT(*) FROM players", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
