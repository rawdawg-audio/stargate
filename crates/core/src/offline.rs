//! The headless renderer's exact frame scheduler and timed parameter events
//! (TDD §5.2).
//!
//! Frame `n` shows time `t = n / fps`. Its audio boundary is
//! `s_n = floor(n · rate / fps)` computed in integers, so there is no
//! accumulated rounding. Before frame `n` is rendered, the analyzer has
//! consumed exactly the samples with index `< s_n` (nothing later: no
//! future input) and every timed event with sample position `≤ s_n` has
//! been applied, in ascending position; events at the same position apply
//! in file order, so the last one wins.

use crate::params::{ParamId, ParamValues};

/// Exact rational frame clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameClock {
    pub sample_rate: u32,
    pub fps: u32,
}

impl FrameClock {
    pub fn new(sample_rate: u32, fps: u32) -> FrameClock {
        FrameClock { sample_rate: sample_rate.max(1), fps: fps.max(1) }
    }

    /// Audio sample boundary of frame `n`.
    pub fn sample_of(&self, n: u64) -> u64 {
        ((n as u128 * self.sample_rate as u128) / self.fps as u128) as u64
    }

    /// Exact time of frame `n` in seconds.
    pub fn time_of(&self, n: u64) -> f64 {
        n as f64 / self.fps as f64
    }

    /// Number of frames covering `seconds` (rounded down, at least 1).
    pub fn frames_for(&self, seconds: f64) -> u64 {
        ((seconds.max(0.0) * self.fps as f64).floor() as u64).max(1)
    }
}

/// A parameter change at an absolute sample position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedEvent {
    pub sample: u64,
    pub id: ParamId,
    /// Plain value.
    pub value: f64,
}

/// Events sorted stably by sample position, applied up to frame boundaries.
#[derive(Clone, Debug, Default)]
pub struct EventTrack {
    events: Vec<TimedEvent>,
    next: usize,
}

impl EventTrack {
    /// Sorts stably (equal positions keep their given order).
    pub fn new(mut events: Vec<TimedEvent>) -> EventTrack {
        events.sort_by_key(|e| e.sample);
        EventTrack { events, next: 0 }
    }

    /// Applies every not-yet-applied event with position `≤ boundary`.
    /// Returns how many were applied.
    pub fn apply_until(&mut self, boundary: u64, values: &mut ParamValues) -> usize {
        let start = self.next;
        while let Some(e) = self.events.get(self.next) {
            if e.sample > boundary {
                break;
            }
            values.set(e.id, e.value);
            self.next += 1;
        }
        self.next - start
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries_are_exact_and_monotone() {
        for (sr, fps) in [(44_100, 30), (48_000, 60), (44_100, 24), (96_000, 25), (192_000, 30)] {
            let c = FrameClock::new(sr, fps);
            let mut prev = 0;
            for n in 0..10_000u64 {
                let s = c.sample_of(n);
                assert!(s >= prev);
                assert!((s as f64 - n as f64 * sr as f64 / fps as f64).abs() < 1.0);
                prev = s;
            }
            // After exactly one second of frames, exactly one second of samples.
            assert_eq!(c.sample_of(fps as u64), sr as u64);
        }
    }

    #[test]
    fn same_position_last_event_wins_and_nothing_from_the_future() {
        let mut t = EventTrack::new(vec![
            TimedEvent { sample: 100, id: ParamId::Hue, value: 10.0 },
            TimedEvent { sample: 50, id: ParamId::Hue, value: 5.0 },
            TimedEvent { sample: 100, id: ParamId::Hue, value: 20.0 },
            TimedEvent { sample: 101, id: ParamId::Hue, value: 99.0 },
        ]);
        let mut v = ParamValues::default();
        assert_eq!(t.apply_until(99, &mut v), 1);
        assert_eq!(v.get(ParamId::Hue), 5.0);
        assert_eq!(t.apply_until(100, &mut v), 2);
        assert_eq!(v.get(ParamId::Hue), 20.0);
        assert_eq!(t.apply_until(100, &mut v), 0);
    }
}
