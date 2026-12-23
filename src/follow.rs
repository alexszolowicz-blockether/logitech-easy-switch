//! Decides when the mouse has to move. No I/O, so every timing case is testable.
//!
//! The computer the keyboard arrives at *wants* the mouse and claims it from
//! the other one, which then *evicts* it. Nothing depends on noticing the
//! Easy-Switch key press itself, so a quick switch cannot be missed.

use std::time::{Duration, Instant};

/// The mouse must stay this long after a keyboard arrival before we stop
/// wanting it: when switching back quickly it may still be on its way out.
const SETTLE: Duration = Duration::from_secs(10);
const CLAIM_RETRY_MIN: Duration = Duration::from_millis(250);
const CLAIM_RETRY_MAX: Duration = Duration::from_secs(5);
/// Repeats an accepted claim, in case the other computer restarted since.
const CLAIM_REPEAT: Duration = Duration::from_secs(30);
/// How long a moved mouse gets to disconnect before the command is repeated.
const EVICT_RETRY: Duration = Duration::from_millis(700);
const FAILED_RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq)]
pub enum Action {
    /// Tell the other computer we want the mouse.
    Claim,
    /// Check that the other computer still wants the mouse, then move it there.
    Evict,
}

pub enum Eviction {
    Sent,
    NotWanted,
    Failed,
}

pub struct Follow {
    keyboard: Option<bool>,
    mouse: bool,
    wanted: bool,
    mouse_since: Option<Instant>,
    claim_at: Instant,
    claim_retry: Duration,
    evicting: bool,
    evict_at: Instant,
}

impl Follow {
    pub fn new(now: Instant) -> Self {
        Self {
            keyboard: None,
            mouse: false,
            wanted: false,
            mouse_since: None,
            claim_at: now,
            claim_retry: CLAIM_RETRY_MIN,
            evicting: false,
            evict_at: now,
        }
    }

    /// Feeds in what is connected right now and returns what to do about it.
    pub fn observe(&mut self, now: Instant, keyboard: bool, mouse: bool) -> Option<Action> {
        // At startup the keyboard may have been here for hours: not an arrival.
        let arrived = self.keyboard == Some(false) && keyboard;
        self.keyboard = Some(keyboard);
        self.mouse = mouse;

        if arrived {
            self.wanted = true;
            self.mouse_since = None;
            self.claim_at = now;
            self.claim_retry = CLAIM_RETRY_MIN;
            self.evicting = false;
        }
        if !keyboard {
            self.wanted = false;
        }

        if self.wanted {
            if mouse {
                let since = *self.mouse_since.get_or_insert(now);
                if now - since >= SETTLE {
                    self.wanted = false;
                }
            } else {
                if self.mouse_since.take().is_some() {
                    self.claim_at = now;
                }
                if now >= self.claim_at {
                    return Some(Action::Claim);
                }
            }
        }
        if self.evicting && mouse && !keyboard && now >= self.evict_at {
            return Some(Action::Evict);
        }
        None
    }

    pub fn claim_done(&mut self, now: Instant, accepted: bool) {
        if accepted {
            self.claim_at = now + CLAIM_REPEAT;
            self.claim_retry = CLAIM_RETRY_MIN;
        } else {
            self.claim_at = now + self.claim_retry;
            self.claim_retry = (self.claim_retry * 2).min(CLAIM_RETRY_MAX);
        }
    }

    pub fn evict_done(&mut self, now: Instant, result: Eviction) {
        match result {
            Eviction::Sent => self.evict_at = now + EVICT_RETRY,
            Eviction::NotWanted => self.evicting = false,
            Eviction::Failed => self.evict_at = now + FAILED_RETRY,
        }
    }

    /// The other computer has the keyboard and wants the mouse too.
    pub fn claimed_by_peer(&mut self, now: Instant) {
        if !self.evicting {
            self.evicting = true;
            self.evict_at = now;
        }
    }

    /// Do we want the mouse and not have it?
    pub fn wants_mouse(&self) -> bool {
        self.wanted && !self.mouse
    }

    pub fn keyboard(&self) -> bool {
        self.keyboard == Some(true)
    }

    pub fn mouse(&self) -> bool {
        self.mouse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sim {
        follow: Follow,
        start: Instant,
    }

    impl Sim {
        /// A daemon that has seen the given devices since startup.
        fn new(keyboard: bool, mouse: bool) -> Self {
            let start = Instant::now();
            let mut follow = Follow::new(start);
            assert_eq!(follow.observe(start, keyboard, mouse), None);
            Self { follow, start }
        }
        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }
        fn see(&mut self, ms: u64, keyboard: bool, mouse: bool) -> Option<Action> {
            self.follow.observe(self.at(ms), keyboard, mouse)
        }
    }

    #[test]
    fn keyboard_arrival_claims_the_mouse_once() {
        let mut s = Sim::new(false, false);
        assert_eq!(s.see(100, true, false), Some(Action::Claim));
        s.follow.claim_done(s.at(100), true);
        assert_eq!(s.see(200, true, false), None);
        assert!(s.follow.wants_mouse());
        assert_eq!(s.see(900, true, true), None);
        assert!(!s.follow.wants_mouse());
    }

    #[test]
    fn keyboard_present_at_startup_claims_nothing() {
        let mut s = Sim::new(true, false);
        assert_eq!(s.see(100, true, false), None);
    }

    #[test]
    fn failed_claim_backs_off_and_stops_when_the_keyboard_leaves() {
        let mut s = Sim::new(false, false);
        assert_eq!(s.see(0, true, false), Some(Action::Claim));
        s.follow.claim_done(s.at(0), false);
        assert_eq!(s.see(200, true, false), None);
        assert_eq!(s.see(250, true, false), Some(Action::Claim));
        s.follow.claim_done(s.at(250), false);
        assert_eq!(s.see(700, true, false), None);
        assert_eq!(s.see(750, true, false), Some(Action::Claim));
        s.follow.claim_done(s.at(750), false);
        assert_eq!(s.see(60_000, false, false), None);
        assert!(!s.follow.wants_mouse());
    }

    #[test]
    fn accepted_claim_is_repeated_while_the_mouse_is_missing() {
        let mut s = Sim::new(false, false);
        assert_eq!(s.see(0, true, false), Some(Action::Claim));
        s.follow.claim_done(s.at(0), true);
        assert_eq!(s.see(29_900, true, false), None);
        assert_eq!(s.see(30_000, true, false), Some(Action::Claim));
    }

    #[test]
    fn claimed_mouse_is_evicted_until_it_leaves() {
        let mut s = Sim::new(false, true);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(0, false, true), Some(Action::Evict));
        s.follow.evict_done(s.at(0), Eviction::Sent);
        assert_eq!(s.see(600, false, true), None);
        assert_eq!(s.see(700, false, true), Some(Action::Evict));
        s.follow.evict_done(s.at(700), Eviction::Sent);
        assert_eq!(s.see(1500, false, false), None);
    }

    #[test]
    fn sleeping_mouse_is_evicted_when_it_wakes_up_here() {
        let mut s = Sim::new(false, false);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(100, false, false), None);
        assert_eq!(s.see(600_000, false, true), Some(Action::Evict));
    }

    #[test]
    fn mouse_moved_by_hand_later_is_left_alone() {
        // Where the keyboard is: settled, so no new claim.
        let mut s = Sim::new(false, false);
        s.see(0, true, true);
        s.see(10_000, true, true);
        assert_eq!(s.see(10_100, true, false), None);
        assert!(!s.follow.wants_mouse());

        // Where the mouse goes: the peer says no, and that is final.
        let mut s = Sim::new(false, false);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(10_100, false, true), Some(Action::Evict));
        s.follow.evict_done(s.at(10_100), Eviction::NotWanted);
        assert_eq!(s.see(60_000, false, true), None);
    }

    #[test]
    fn keyboard_returning_before_the_mouse_left_gets_it_back() {
        // The peer claimed the mouse, then the keyboard came back here while
        // the mouse was still on its way out.
        let mut s = Sim::new(false, true);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(0, false, true), Some(Action::Evict));
        s.follow.evict_done(s.at(0), Eviction::Sent);
        assert_eq!(s.see(100, true, true), None);
        assert_eq!(s.see(900, true, true), None, "no longer evicting");
        assert_eq!(s.see(1000, true, false), Some(Action::Claim));
    }

    #[test]
    fn unreachable_peer_never_gets_the_mouse_sent() {
        let mut s = Sim::new(false, true);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(0, false, true), Some(Action::Evict));
        s.follow.evict_done(s.at(0), Eviction::Failed);
        assert_eq!(s.see(1900, false, true), None);
        assert_eq!(s.see(2000, false, true), Some(Action::Evict));
    }

    #[test]
    fn claim_received_while_the_keyboard_is_still_here_waits() {
        let mut s = Sim::new(true, true);
        s.follow.claimed_by_peer(s.at(0));
        assert_eq!(s.see(0, true, true), None);
        assert_eq!(s.see(100, false, true), Some(Action::Evict));
    }
}
