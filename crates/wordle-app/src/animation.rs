use wordle_core::WORD_LENGTH;

#[derive(Clone, Copy)]
pub(super) enum Effect {
    Flip,
    Shake,
}

#[derive(Clone, Copy)]
pub(super) struct Animation {
    pub effect: Effect,
    pub start: u64,
}

const STAGGER: u64 = 108;
const HALF: u64 = 150;
const SHAKE: [i16; 10] = [0, -1, 2, -2, 2, -2, 1, -1, 1, 0];

impl Animation {
    pub fn finished(self, now: u64) -> bool {
        let duration = match self.effect {
            Effect::Flip => STAGGER * (WORD_LENGTH as u64 - 1) + HALF * 2,
            Effect::Shake => SHAKE.len() as u64 * 32,
        };
        now.saturating_sub(self.start) >= duration
    }

    pub fn shake(self, now: u64) -> i16 {
        if matches!(self.effect, Effect::Shake) {
            let frame = now.saturating_sub(self.start) / 32;
            return SHAKE.get(frame as usize).copied().unwrap_or_default();
        }
        0
    }

    /// Vertical projection of a tile rotating around its horizontal center.
    /// The new color becomes visible only after the midpoint.
    pub fn flip(self, now: u64, column: usize) -> (bool, u8) {
        if !matches!(self.effect, Effect::Flip) {
            return (true, 100);
        }
        let elapsed = now.saturating_sub(self.start + STAGGER * column as u64);
        if elapsed >= HALF * 2 {
            return (true, 100);
        }
        let angle = std::f32::consts::FRAC_PI_2 * elapsed as f32 / HALF as f32;
        (elapsed >= HALF, (100.0 * angle.cos().abs()).round() as u8)
    }
}
