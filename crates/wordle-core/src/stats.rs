use crate::{Game, MAX_GUESSES, Outcome};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub played: u32,
    pub streak: u32,
    pub best: u32,
    pub distribution: [u32; MAX_GUESSES],
}

impl Stats {
    pub fn win_percent(&self) -> u32 {
        if self.played == 0 {
            return 0;
        }
        let wins: u64 = self.distribution.iter().copied().map(u64::from).sum();
        ((wins * 100 + u64::from(self.played) / 2) / u64::from(self.played)) as u32
    }

    /// The caller records a completed game once, together with the last move.
    pub fn record(&mut self, game: &Game) {
        match game.outcome() {
            Outcome::Playing => return,
            Outcome::Lost => self.streak = 0,
            Outcome::Won => {
                self.streak += 1;
                self.best = self.best.max(self.streak);
                self.distribution[game.rows().len() - 1] += 1;
            }
        }
        self.played += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribution_and_streak_only_include_finished_rounds() {
        let mut stats = Stats::default();
        assert_eq!(stats.win_percent(), 0);
        let mut game = Game::new("apple").unwrap();
        game.submit("alley").unwrap();
        stats.record(&game);
        assert_eq!(stats.played, 0);
        game.submit("apple").unwrap();
        stats.record(&game);
        assert_eq!((stats.streak, stats.best, stats.distribution[1]), (1, 1, 1));
        let mut loss = Game::new("apple").unwrap();
        for _ in 0..MAX_GUESSES {
            loss.submit("alley").unwrap();
        }
        stats.record(&loss);
        assert_eq!(
            (stats.played, stats.streak, stats.best, stats.win_percent()),
            (2, 0, 1, 50)
        );
    }
}
