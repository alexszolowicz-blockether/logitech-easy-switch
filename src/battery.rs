//! Decides when to read a battery and when to warn about it.

use std::time::{Duration, Instant};

use crate::hidpp::{Battery, Result};

/// Reading takes up to a few seconds if the device does not answer. Waiting
/// this long after a switch keeps that out of the way of moving the mouse.
const AFTER_SWITCH: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);
const REMIND: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Monitor {
    read_at: Instant,
    warned_at: Option<Instant>,
}

impl Monitor {
    pub fn new(now: Instant) -> Self {
        Self {
            read_at: now + AFTER_SWITCH,
            warned_at: None,
        }
    }

    /// Some device connected or disconnected.
    pub fn switched(&mut self, now: Instant) {
        self.read_at = now + AFTER_SWITCH;
    }

    pub fn due(&self, now: Instant) -> bool {
        now >= self.read_at
    }

    /// Takes a reading and returns the charge if the user should be warned,
    /// which is at `low` percent and below.
    pub fn record(&mut self, now: Instant, reading: &Result<Battery>, low: u8) -> Option<u8> {
        let Ok(battery) = reading else {
            self.read_at = now + RETRY;
            return None;
        };
        self.read_at = now + EVERY;
        if low == 0 || battery.charging || battery.percent > low {
            self.warned_at = None;
            return None;
        }
        if self.warned_at.is_some_and(|at| now - at < REMIND) {
            return None;
        }
        self.warned_at = Some(now);
        Some(battery.percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hidpp::Error;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn at(percent: u8) -> Result<Battery> {
        Ok(Battery {
            percent,
            charging: false,
        })
    }

    #[test]
    fn warns_once_a_day_while_low() {
        let t = Instant::now();
        let mut m = Monitor::new(t);
        assert_eq!(m.record(t, &at(50), 20), None);
        assert_eq!(m.record(t + HOUR, &at(20), 20), Some(20));
        assert_eq!(m.record(t + HOUR * 2, &at(18), 20), None);
        assert_eq!(m.record(t + HOUR * 25, &at(15), 20), Some(15));
    }

    #[test]
    fn charging_silences_and_rearms() {
        let t = Instant::now();
        let mut m = Monitor::new(t);
        assert_eq!(
            m.record(
                t,
                &Ok(Battery {
                    percent: 5,
                    charging: true
                }),
                20
            ),
            None
        );
        assert_eq!(m.record(t + HOUR, &at(10), 20), Some(10));
        m.record(t + HOUR * 2, &at(100), 20);
        assert_eq!(m.record(t + HOUR * 3, &at(20), 20), Some(20));
    }

    #[test]
    fn a_failed_reading_is_retried_and_changes_nothing() {
        let t = Instant::now();
        let mut m = Monitor::new(t);
        assert_eq!(m.record(t, &at(10), 20), Some(10));
        assert_eq!(m.record(t + HOUR, &Err(Error::NoReply), 20), None);
        assert!(!m.due(t + HOUR + RETRY - Duration::from_secs(1)));
        assert!(m.due(t + HOUR + RETRY));
        assert_eq!(m.record(t + HOUR * 2, &at(10), 20), None);
    }

    #[test]
    fn reads_soon_after_a_switch_but_not_during_one() {
        let t = Instant::now();
        let mut m = Monitor::new(t);
        m.record(t, &at(50), 20);
        assert!(!m.due(t + AFTER_SWITCH));
        m.switched(t + HOUR);
        assert!(!m.due(t + HOUR));
        assert!(m.due(t + HOUR + AFTER_SWITCH));
    }

    #[test]
    fn zero_turns_warnings_off() {
        let t = Instant::now();
        assert_eq!(Monitor::new(t).record(t, &at(0), 0), None);
    }
}
