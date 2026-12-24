//! Small, bounded admission controls before protocol-specific work.
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub struct Budget {
    burst: u32,
    per_second: f64,
    remaining: f64,
    last: Instant,
}

impl Budget {
    pub fn new(burst: u32, per_second: f64) -> Self {
        Self {
            burst,
            per_second,
            remaining: burst.into(),
            last: Instant::now(),
        }
    }

    pub fn take(&mut self, count: u32) -> bool {
        let now = Instant::now();
        let earned = now.duration_since(self.last).as_secs_f64() * self.per_second;
        self.last = now;
        self.remaining = (self.remaining + earned).min(self.burst.into());
        if self.remaining < f64::from(count) {
            return false;
        }
        self.remaining -= f64::from(count);
        true
    }
}

struct Peer {
    rate: Budget,
    slots: Arc<Semaphore>,
}

pub struct SshAdmission {
    slots: Arc<Semaphore>,
    rate: Budget,
    peers: HashMap<IpAddr, Peer>,
    prune: Instant,
}

const PER_IP: usize = 4;
const MAX_PEERS: usize = 1024;

impl SshAdmission {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            slots: Arc::new(Semaphore::new(max_sessions)),
            rate: Budget::new(16, 5.0),
            peers: HashMap::new(),
            prune: Instant::now(),
        }
    }

    pub fn admit(
        &mut self,
        address: IpAddr,
    ) -> Option<(OwnedSemaphorePermit, OwnedSemaphorePermit)> {
        let global = self.slots.clone().try_acquire_owned().ok()?;
        if self.prune.elapsed() >= Duration::from_secs(30) {
            self.peers.retain(|_, entry| {
                entry.slots.available_permits() != PER_IP
                    || entry.rate.last.elapsed() < Duration::from_secs(60)
            });
            self.prune = Instant::now();
        }
        let address = address.to_canonical();
        if self.peers.len() >= MAX_PEERS && !self.peers.contains_key(&address) {
            return None;
        }
        let peer = self.peers.entry(address).or_insert_with(|| Peer {
            slots: Arc::new(Semaphore::new(PER_IP)),
            rate: Budget::new(8, 0.5),
        });
        let slot = peer.slots.clone().try_acquire_owned().ok()?;
        if !peer.rate.take(1) || !self.rate.take(1) {
            return None;
        }
        Some((global, slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_slot_limits_are_released_on_drop() {
        let mut limiter = SshAdmission::new(5);
        let one = "127.0.0.1".parse().unwrap();
        let two = "127.0.0.2".parse().unwrap();
        let first = (0..4)
            .map(|_| limiter.admit(one).unwrap())
            .collect::<Vec<_>>();
        assert!(limiter.admit(one).is_none());
        let _other = limiter.admit(two).unwrap();
        assert!(limiter.admit(two).is_none());
        drop(first);
        assert!(limiter.admit(one).is_some());
    }

    #[test]
    fn oversized_events_exhaust_the_budget_without_underflow() {
        let mut budget = Budget::new(10, 0.0);
        assert!(!budget.take(u32::MAX));
        assert!(budget.take(10));
        assert!(!budget.take(1));
    }
}
