//! Pomodoro: two clocks (Focus, Break) and the rules between them. Pure: time comes in as `now`.

use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Focus, Break }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Ready, Running, Paused, Done }

/// Shortest and longest duration a mode may be set to, in minutes.
pub fn limits(m: Mode) -> (u32, u32) {
    match m { Mode::Focus => (1, 90), Mode::Break => (1, 30) }
}

pub fn clamp_min(m: Mode, min: u32) -> u32 {
    let (lo, hi) = limits(m);
    min.clamp(lo, hi)
}

/// Seconds until `ends`, rounded up: 24:59.4 shows as 25:00, and 0 only once time is really up.
fn secs_until(ends: Instant, now: Instant) -> u32 {
    let d = ends.saturating_duration_since(now);
    (d.as_secs() + u64::from(d.subsec_nanos() > 0)) as u32
}

/// One mode's countdown. `left_s` is what is left while not running; `ends` is set while running.
#[derive(Clone, Copy, Debug)]
struct Clock { phase: Phase, total_s: u32, left_s: u32, ends: Option<Instant> }

impl Clock {
    fn ready(min: u32) -> Clock {
        Clock { phase: Phase::Ready, total_s: min * 60, left_s: min * 60, ends: None }
    }
    fn left(&self, now: Instant) -> u32 {
        match (self.phase, self.ends) {
            (Phase::Running, Some(e)) => secs_until(e, now),
            _ => self.left_s,
        }
    }
    fn pause(&mut self, now: Instant) {
        if self.phase != Phase::Running { return; }
        self.left_s = self.left(now);
        self.ends = None;
        self.phase = Phase::Paused;
    }
    fn run(&mut self, now: Instant) {
        self.ends = Some(now + std::time::Duration::from_secs(self.left_s.into()));
        self.phase = Phase::Running;
    }
}

/// Both clocks, the mode shown in the panel, and the durations to remember.
pub struct Pomo {
    pub active: Mode,
    focus: Clock,
    brk: Clock,
    focus_min: u32,
    break_min: u32,
}

impl Pomo {
    pub fn new(focus_min: u32, break_min: u32) -> Pomo {
        let (focus_min, break_min) = (clamp_min(Mode::Focus, focus_min), clamp_min(Mode::Break, break_min));
        Pomo { active: Mode::Focus, focus: Clock::ready(focus_min), brk: Clock::ready(break_min), focus_min, break_min }
    }

    /// Saved duration of `m`, in minutes.
    pub fn minutes(&self, m: Mode) -> u32 {
        match m { Mode::Focus => self.focus_min, Mode::Break => self.break_min }
    }
    fn set_minutes(&mut self, m: Mode, min: u32) {
        let min = clamp_min(m, min);
        match m { Mode::Focus => self.focus_min = min, Mode::Break => self.break_min = min }
    }
    fn clock(&self, m: Mode) -> &Clock {
        match m { Mode::Focus => &self.focus, Mode::Break => &self.brk }
    }
    fn clock_mut(&mut self, m: Mode) -> &mut Clock {
        match m { Mode::Focus => &mut self.focus, Mode::Break => &mut self.brk }
    }
    fn other(m: Mode) -> Mode {
        match m { Mode::Focus => Mode::Break, Mode::Break => Mode::Focus }
    }

    pub fn phase(&self, m: Mode) -> Phase { self.clock(m).phase }

    pub fn left_secs(&self, m: Mode, now: Instant) -> u32 { self.clock(m).left(now) }

    /// Show `m` in the panel. A clock left running in the other mode is paused, not reset.
    pub fn select(&mut self, m: Mode, now: Instant) {
        if m == self.active { return; }
        self.clock_mut(self.active).pause(now);
        self.active = m;
    }

    /// Quick pick (20/40/60 or 5/10/15): only while the shown mode is Ready.
    pub fn preset(&mut self, min: u32) {
        let m = self.active;
        if self.phase(m) != Phase::Ready { return; }
        self.set_minutes(m, min);
        *self.clock_mut(m) = Clock::ready(self.minutes(m));
    }

    /// − / + by `delta_min` minutes. Ready: the duration. Running/Paused: only what is left,
    /// never under 1:00 and never over the mode's limit.
    pub fn nudge(&mut self, delta_min: i32, now: Instant) {
        let m = self.active;
        match self.phase(m) {
            Phase::Ready => {
                let min = (self.minutes(m) as i32 + delta_min).max(0) as u32;
                self.set_minutes(m, min);
                *self.clock_mut(m) = Clock::ready(self.minutes(m));
            }
            Phase::Running | Phase::Paused => {
                let cap = limits(m).1 * 60;
                let c = self.clock_mut(m);
                let left = c.left(now) as i64;
                let want = left + i64::from(delta_min) * 60;
                let new = if delta_min < 0 {
                    if left <= 60 { return; }
                    want.max(60)
                } else {
                    want.min(cap as i64).max(left)
                };
                let delta = new - left;
                c.total_s = (c.total_s as i64 + delta).max(new) as u32;
                c.left_s = new as u32;
                if c.phase == Phase::Running { c.run(now); }
            }
            Phase::Done => {}
        }
    }

    /// Start the shown mode from Ready (its duration is the one remembered). A clock running in
    /// the other mode is paused first: only one ever runs.
    pub fn start(&mut self, now: Instant) {
        let m = self.active;
        if self.phase(m) != Phase::Ready { return; }
        self.clock_mut(Self::other(m)).pause(now);
        *self.clock_mut(m) = Clock::ready(self.minutes(m));
        self.clock_mut(m).run(now);
    }

    pub fn pause(&mut self, now: Instant) {
        let m = self.active;
        self.clock_mut(m).pause(now);
    }

    pub fn resume(&mut self, now: Instant) {
        let m = self.active;
        if self.phase(m) != Phase::Paused { return; }
        self.clock_mut(Self::other(m)).pause(now);
        self.clock_mut(m).run(now);
    }

    /// Back to Ready with the saved duration.
    pub fn reset(&mut self) {
        let m = self.active;
        if matches!(self.phase(m), Phase::Running | Phase::Paused) {
            *self.clock_mut(m) = Clock::ready(self.minutes(m));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn s(n: u64) -> Duration { Duration::from_secs(n) }

    #[test]
    fn start_counts_down_from_the_duration() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        assert_eq!(p.phase(Mode::Focus), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(61)), 40 * 60 - 61);
    }

    #[test]
    fn start_remembers_the_duration() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.preset(20);
        p.nudge(1, t0);
        p.start(t0);
        assert_eq!(p.minutes(Mode::Focus), 21);
        assert_eq!(p.left_secs(Mode::Focus, t0), 21 * 60);
    }

    #[test]
    fn pause_freezes_and_resume_continues() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        p.pause(t0 + s(10));
        assert_eq!(p.phase(Mode::Focus), Phase::Paused);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(100)), 2390);
        p.resume(t0 + s(100));
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(110)), 2380);
    }

    #[test]
    fn reset_returns_to_saved_duration() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        p.reset();
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(500)), 2400);
    }

    #[test]
    fn nudge_ready_changes_duration_within_limits() {
        let t0 = Instant::now();
        let mut p = Pomo::new(1, 30);
        p.nudge(-1, t0);
        assert_eq!(p.minutes(Mode::Focus), 1);
        p.nudge(1, t0);
        assert_eq!(p.minutes(Mode::Focus), 2);
        p.select(Mode::Break, t0);
        p.nudge(1, t0);
        assert_eq!(p.minutes(Mode::Break), 30);
    }

    #[test]
    fn nudge_running_changes_only_what_is_left() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        p.nudge(1, t0 + s(5));
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(5)), 2395 + 60);
        assert_eq!(p.minutes(Mode::Focus), 40);
    }

    #[test]
    fn nudge_never_goes_under_a_minute() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2, 10);
        p.start(t0);
        p.nudge(-1, t0 + s(30)); // 1:30 left -> 1:00
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(30)), 60);
        p.nudge(-1, t0 + s(50)); // 0:40 left -> unchanged
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(50)), 40);
    }

    #[test]
    fn nudge_running_caps_at_limit() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 30);
        p.select(Mode::Break, t0);
        p.start(t0);
        p.nudge(1, t0);
        assert_eq!(p.left_secs(Mode::Break, t0), 1800);
    }

    #[test]
    fn switching_mode_pauses_the_running_one() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        p.select(Mode::Break, t0 + s(5));
        assert_eq!(p.active, Mode::Break);
        assert_eq!(p.phase(Mode::Focus), Phase::Paused);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(500)), 2395);
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        p.select(Mode::Focus, t0 + s(9));
        assert_eq!(p.active, Mode::Focus);
        assert_eq!(p.phase(Mode::Focus), Phase::Paused);
    }

    #[test]
    fn starting_one_pauses_the_other() {
        let t0 = Instant::now();
        let mut p = Pomo::new(40, 10);
        p.start(t0);
        p.select(Mode::Break, t0 + s(5));
        p.start(t0 + s(6));
        assert_eq!(p.phase(Mode::Focus), Phase::Paused);
        assert_eq!(p.phase(Mode::Break), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(60)), 2395);
    }
}
