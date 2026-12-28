//! Pomodoro: two clocks (Focus, Break) and the rules between them. Pure: time comes in as `now`.

use std::time::{Duration, Instant};

/// How long "time is up" lasts (pulse, strip, capsule) before it clears by itself.
pub const DONE_FOR: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Focus, Break }

impl Mode {
    pub fn other(self) -> Mode {
        match self { Mode::Focus => Mode::Break, Mode::Break => Mode::Focus }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Ready, Running, Paused, Done }

/// Shortest and longest duration a mode may be set to, in seconds.
pub fn limits(m: Mode) -> (u32, u32) {
    match m { Mode::Focus => (60, 5400), Mode::Break => (60, 1800) }
}

pub fn clamp_secs(m: Mode, s: u32) -> u32 {
    let (lo, hi) = limits(m);
    s.clamp(lo, hi)
}

/// Seconds until `ends`, rounded up: 24:59.4 shows as 25:00, and 0 only once time is really up.
fn secs_until(ends: Instant, now: Instant) -> u32 {
    let d = ends.saturating_duration_since(now);
    (d.as_secs() + u64::from(d.subsec_nanos() > 0)) as u32
}

/// One mode's countdown. `left_s` is what is left while not running; `ends` is set while running.
/// `done_at` is when time ran out (noticed by `tick`), while Done.
#[derive(Clone, Copy, Debug)]
struct Clock { phase: Phase, total_s: u32, left_s: u32, ends: Option<Instant>, done_at: Option<Instant> }

impl Clock {
    fn ready(s: u32) -> Clock {
        Clock { phase: Phase::Ready, total_s: s, left_s: s, ends: None, done_at: None }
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
        self.ends = Some(now + Duration::from_secs(self.left_s.into()));
        self.phase = Phase::Running;
    }
}

/// Both clocks, the mode shown in the panel, and the durations to remember.
pub struct Pomo {
    pub active: Mode,
    focus: Clock,
    brk: Clock,
    focus_s: u32,
    break_s: u32,
}

impl Pomo {
    pub fn new(focus_s: u32, break_s: u32) -> Pomo {
        let (focus_s, break_s) = (clamp_secs(Mode::Focus, focus_s), clamp_secs(Mode::Break, break_s));
        Pomo { active: Mode::Focus, focus: Clock::ready(focus_s), brk: Clock::ready(break_s), focus_s, break_s }
    }

    /// Saved duration of `m`, in seconds.
    pub fn duration(&self, m: Mode) -> u32 {
        match m { Mode::Focus => self.focus_s, Mode::Break => self.break_s }
    }
    /// Set the duration of `m` (clamped) and put its clock back to Ready.
    fn set_ready(&mut self, m: Mode, s: u32) {
        let s = clamp_secs(m, s);
        match m { Mode::Focus => self.focus_s = s, Mode::Break => self.break_s = s }
        *self.clock_mut(m) = Clock::ready(s);
    }
    fn clock(&self, m: Mode) -> &Clock {
        match m { Mode::Focus => &self.focus, Mode::Break => &self.brk }
    }
    fn clock_mut(&mut self, m: Mode) -> &mut Clock {
        match m { Mode::Focus => &mut self.focus, Mode::Break => &mut self.brk }
    }

    pub fn phase(&self, m: Mode) -> Phase { self.clock(m).phase }

    pub fn left_secs(&self, m: Mode, now: Instant) -> u32 { self.clock(m).left(now) }

    /// Show `m` in the panel. A clock left running in the other mode is paused, not reset.
    pub fn select(&mut self, m: Mode, now: Instant) {
        if m == self.active { return; }
        self.clock_mut(self.active).pause(now);
        self.active = m;
    }

    /// Ready, or Done (the panel shows a finished mode as ready to go again).
    fn idle(&self, m: Mode) -> bool {
        matches!(self.phase(m), Phase::Ready | Phase::Done)
    }

    /// Quick pick (20/40/60 or 5/10/15): only while the shown mode is idle.
    pub fn preset(&mut self, min: u32) {
        let m = self.active;
        if !self.idle(m) { return; }
        self.set_ready(m, min * 60);
    }

    /// A duration typed in the panel: only while the shown mode is idle. Clamped; the clock goes
    /// back to Ready. False (and nothing changes) while it runs or is paused.
    pub fn set_duration(&mut self, s: u32) -> bool {
        let m = self.active;
        if !self.idle(m) { return false; }
        self.set_ready(m, s);
        true
    }

    /// − / + by `delta_min` minutes. Ready: the duration, its seconds kept. Running/Paused: only
    /// what is left,
    /// never under 1:00 and never over the mode's limit.
    pub fn nudge(&mut self, delta_min: i32, now: Instant) {
        let m = self.active;
        match self.phase(m) {
            Phase::Ready | Phase::Done => {
                let s = (self.duration(m) as i64 + i64::from(delta_min) * 60).max(0) as u32;
                self.set_ready(m, s);
            }
            Phase::Running | Phase::Paused => {
                let cap = limits(m).1;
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
        }
    }

    /// Start the shown mode from Ready or Done (its duration is the one remembered). A clock
    /// running in the other mode is paused first: only one ever runs.
    pub fn start(&mut self, now: Instant) {
        let m = self.active;
        if !self.idle(m) { return; }
        self.settle_other(m, now);
        *self.clock_mut(m) = Clock::ready(self.duration(m));
        self.clock_mut(m).run(now);
    }

    pub fn pause(&mut self, now: Instant) {
        let m = self.active;
        self.clock_mut(m).pause(now);
    }

    pub fn resume(&mut self, now: Instant) {
        let m = self.active;
        if self.phase(m) != Phase::Paused { return; }
        self.settle_other(m, now);
        self.clock_mut(m).run(now);
    }

    /// Before `m` runs: the other clock is paused if running, and a time-up it shows ends (the
    /// user chose what comes next, so its strip must not offer it again).
    fn settle_other(&mut self, m: Mode, now: Instant) {
        let o = m.other();
        if self.phase(o) == Phase::Done { *self.clock_mut(o) = Clock::ready(self.duration(o)); }
        self.clock_mut(o).pause(now);
    }

    /// Advance time. Returns the mode whose time just ran out (once). A mode Done for
    /// `DONE_FOR` goes back to Ready by itself.
    pub fn tick(&mut self, now: Instant) -> Option<Mode> {
        let mut finished = None;
        for m in [Mode::Focus, Mode::Break] {
            let dur = self.duration(m);
            let c = self.clock_mut(m);
            match c.phase {
                Phase::Done if c.done_at.is_some_and(|d| now.saturating_duration_since(d) >= DONE_FOR) => {
                    *c = Clock::ready(dur);
                }
                Phase::Running if c.left(now) == 0 => {
                    c.phase = Phase::Done;
                    c.left_s = 0;
                    c.ends = None;
                    c.done_at = Some(now);
                    finished = Some(m);
                }
                _ => {}
            }
        }
        finished
    }

    fn done_mode(&self) -> Option<Mode> {
        [Mode::Focus, Mode::Break].into_iter().find(|m| self.phase(*m) == Phase::Done)
    }

    /// Strip "Start": the finished mode goes back to Ready and the other one runs, resumed from
    /// what was left if it was paused, else from its saved duration.
    pub fn start_next(&mut self, now: Instant) {
        let Some(d) = self.done_mode() else { return };
        *self.clock_mut(d) = Clock::ready(self.duration(d));
        let n = d.other();
        if self.phase(n) != Phase::Paused { *self.clock_mut(n) = Clock::ready(self.duration(n)); }
        self.clock_mut(n).run(now);
        self.active = n;
    }

    /// Strip "✕": time-up ends, nothing starts.
    pub fn dismiss(&mut self) {
        if let Some(d) = self.done_mode() { *self.clock_mut(d) = Clock::ready(self.duration(d)); }
    }

    /// Opening the panel while time is up ends it; the panel shows the next mode.
    pub fn open_panel(&mut self) {
        if let Some(d) = self.done_mode() {
            self.dismiss();
            self.active = d.other();
        }
    }

    /// How long time-up has been showing (None when no mode is Done).
    pub fn done_for(&self, now: Instant) -> Option<Duration> {
        let d = self.done_mode()?;
        self.clock(d).done_at.map(|t| now.saturating_duration_since(t))
    }

    /// The tick timer is only needed while a clock runs or time-up is showing.
    pub fn needs_tick(&self) -> bool {
        [Mode::Focus, Mode::Break].iter().any(|m| matches!(self.phase(*m), Phase::Running | Phase::Done))
    }

    /// What the header capsule, the edge tab and the tray tooltip show: Running, else Done,
    /// else Paused; None when both are Ready.
    pub fn badge(&self, now: Instant) -> Option<Badge> {
        [Phase::Running, Phase::Done, Phase::Paused].into_iter().find_map(|ph| {
            [Mode::Focus, Mode::Break].into_iter().find(|m| self.phase(*m) == ph)
                .map(|m| Badge { mode: m, phase: ph, left_s: self.left_secs(m, now) })
        })
    }

    /// Share of the countdown already used, 0..=1.
    pub fn progress(&self, m: Mode, now: Instant) -> f32 {
        let c = self.clock(m);
        match c.phase {
            Phase::Ready => 0.0,
            Phase::Done => 1.0,
            _ if c.total_s == 0 => 1.0,
            _ => (1.0 - c.left(now) as f32 / c.total_s as f32).clamp(0.0, 1.0),
        }
    }

    /// Back to Ready with the saved duration.
    pub fn reset(&mut self) {
        let m = self.active;
        if matches!(self.phase(m), Phase::Running | Phase::Paused) {
            *self.clock_mut(m) = Clock::ready(self.duration(m));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Badge { pub mode: Mode, pub phase: Phase, pub left_s: u32 }

/// "MM:SS", minutes zero-padded to two digits (the longest is 90:00).
pub fn clock_text(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn mode_name(m: Mode) -> &'static str {
    match m { Mode::Focus => "Focus", Mode::Break => "Break" }
}

/// Tray icon tooltip.
pub fn tooltip(b: Option<Badge>) -> String {
    let Some(b) = b else { return "To-do List".into() };
    let what = match (b.phase, b.mode) {
        (Phase::Done, Mode::Focus) => "Focus complete".into(),
        (Phase::Done, Mode::Break) => "Break over".into(),
        (Phase::Paused, m) => format!("{} paused {}", mode_name(m), clock_text(b.left_s)),
        (_, m) => format!("{} {}", mode_name(m), clock_text(b.left_s)),
    };
    format!("To-do List · {what}")
}

/// "M:SS" with no leading zero on the minutes, as typed: "7:30", "25:30".
pub fn short_clock(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

/// What was typed in the panel's digits, in seconds: "25" is minutes, "25:30" or "25.30" minutes
/// and seconds, ":45" seconds. `Ok(None)` when blank (cancel); `Err` when it is not a duration.
/// Not clamped: the caller clamps to the mode's limits.
pub fn parse_duration(text: &str) -> Result<Option<u32>, ()> {
    let t = text.trim();
    if t.is_empty() { return Ok(None); }
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let (min, sec) = match t.split_once([':', '.']) {
        Some((m, s)) => (m, Some(s)),
        None => (t, None),
    };
    if min.len() > 3 || !digits(min) { return Err(()); }
    let min_v: u32 = if min.is_empty() { 0 } else { min.parse().map_err(|_| ())? };
    match sec {
        None if min.is_empty() => Err(()),
        None => Ok(Some(min_v * 60)),
        Some(s) => {
            if s.len() != 2 || !digits(s) { return Err(()); }
            let sec_v: u32 = s.parse().map_err(|_| ())?;
            if sec_v > 59 { return Err(()); }
            Ok(Some(min_v * 60 + sec_v))
        }
    }
}

/// What the digits field keeps while typing: ASCII digits, ':' and '.', at most 6 of them.
pub fn filter_typed(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_digit() || *c == ':' || *c == '.').take(6).collect()
}

/// A duration as the strip says it: "10 min" when whole minutes, else "7:30".
fn spoken(s: u32) -> String {
    if s % 60 == 0 { format!("{} min", s / 60) } else { short_clock(s) }
}

/// Title and line of the time-up strip after `done` ran out. The next mode resumes from
/// `next_paused_left` if it is paused, else starts its `next_s` seconds.
pub fn strip_text(done: Mode, next_s: u32, next_paused_left: Option<u32>) -> (String, String) {
    let sub = match (done, next_paused_left) {
        (Mode::Focus, Some(l)) => format!("Take a break? {} left", clock_text(l)),
        (Mode::Focus, None) => format!("Take a {} break?", spoken(next_s)),
        (Mode::Break, Some(l)) => format!("Back to focus? {} left", clock_text(l)),
        (Mode::Break, None) => format!("Back to focus for {}?", spoken(next_s)),
    };
    let title = match done { Mode::Focus => "Focus complete", Mode::Break => "Break over" };
    (title.into(), sub)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn s(n: u64) -> Duration { Duration::from_secs(n) }

    #[test]
    fn start_counts_down_from_the_duration() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        assert_eq!(p.phase(Mode::Focus), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(61)), 40 * 60 - 61);
    }

    #[test]
    fn start_remembers_the_duration() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        p.preset(20);
        p.nudge(1, t0);
        p.start(t0);
        assert_eq!(p.duration(Mode::Focus), 1260);
        assert_eq!(p.left_secs(Mode::Focus, t0), 21 * 60);
    }

    #[test]
    fn pause_freezes_and_resume_continues() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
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
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        p.reset();
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(500)), 2400);
    }

    #[test]
    fn nudge_ready_changes_duration_within_limits() {
        let t0 = Instant::now();
        let mut p = Pomo::new(60, 1800);
        p.nudge(-1, t0);
        assert_eq!(p.duration(Mode::Focus), 60);
        p.nudge(1, t0);
        assert_eq!(p.duration(Mode::Focus), 120);
        p.select(Mode::Break, t0);
        p.nudge(1, t0);
        assert_eq!(p.duration(Mode::Break), 1800);
    }

    #[test]
    fn nudge_running_changes_only_what_is_left() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        p.nudge(1, t0 + s(5));
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(5)), 2395 + 60);
        assert_eq!(p.duration(Mode::Focus), 2400);
    }

    #[test]
    fn nudge_never_goes_under_a_minute() {
        let t0 = Instant::now();
        let mut p = Pomo::new(120, 600);
        p.start(t0);
        p.nudge(-1, t0 + s(30)); // 1:30 left -> 1:00
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(30)), 60);
        p.nudge(-1, t0 + s(50)); // 0:40 left -> unchanged
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(50)), 40);
    }

    #[test]
    fn nudge_running_caps_at_limit() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 1800);
        p.select(Mode::Break, t0);
        p.start(t0);
        p.nudge(1, t0);
        assert_eq!(p.left_secs(Mode::Break, t0), 1800);
    }

    #[test]
    fn switching_mode_pauses_the_running_one() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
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

    /// Focus 1 min, started at t0 and run out (Done) at t0+60s.
    fn focus_done(t0: Instant) -> Pomo {
        let mut p = Pomo::new(60, 600);
        p.start(t0);
        assert_eq!(p.tick(t0 + s(60)), Some(Mode::Focus));
        p
    }

    /// Focus paused at 18:42, then Break (10 min) run out.
    fn break_done_with_focus_paused(t0: Instant) -> (Pomo, Instant) {
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        p.select(Mode::Break, t0 + s(1278));
        p.start(t0 + s(1278));
        let end = t0 + s(1278 + 600);
        assert_eq!(p.tick(end), Some(Mode::Break));
        (p, end)
    }

    #[test]
    fn tick_reports_done_once() {
        let t0 = Instant::now();
        let mut p = Pomo::new(60, 600);
        p.start(t0);
        assert_eq!(p.tick(t0 + s(59)), None);
        assert_eq!(p.tick(t0 + s(60)), Some(Mode::Focus));
        assert_eq!(p.tick(t0 + s(61)), None);
        assert_eq!(p.phase(Mode::Focus), Phase::Done);
    }

    #[test]
    fn late_tick_finishes_once() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        let late = t0 + s(10 * 3600);
        assert_eq!(p.tick(late), Some(Mode::Focus));
        assert_eq!(p.left_secs(Mode::Focus, late), 0);
        assert_eq!(p.tick(late + s(1)), None);
    }

    #[test]
    fn start_next_after_focus_runs_break() {
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        p.start_next(t0 + s(62));
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.phase(Mode::Break), Phase::Running);
        assert_eq!(p.left_secs(Mode::Break, t0 + s(62)), 600);
        assert_eq!(p.active, Mode::Break);
    }

    #[test]
    fn start_next_resumes_paused_other() {
        let t0 = Instant::now();
        let (mut p, end) = break_done_with_focus_paused(t0);
        p.start_next(end + s(2));
        assert_eq!(p.phase(Mode::Focus), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, end + s(2)), 1122);
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        assert_eq!(p.active, Mode::Focus);
    }

    #[test]
    fn done_clears_after_30_seconds() {
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        assert_eq!(p.tick(t0 + s(89)), None);
        assert_eq!(p.phase(Mode::Focus), Phase::Done);
        assert_eq!(p.tick(t0 + s(90)), None);
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.badge(t0 + s(90)), None);
        assert!(!p.needs_tick());
    }

    #[test]
    fn done_clearing_reveals_paused_badge() {
        let t0 = Instant::now();
        let (mut p, end) = break_done_with_focus_paused(t0);
        p.tick(end + s(30));
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        assert_eq!(p.badge(end + s(30)), Some(Badge { mode: Mode::Focus, phase: Phase::Paused, left_s: 1122 }));
    }

    #[test]
    fn dismiss_starts_nothing() {
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        p.dismiss();
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        assert!(!p.needs_tick());
    }

    #[test]
    fn open_panel_ends_done_and_shows_next_mode() {
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        p.open_panel();
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        assert_eq!(p.active, Mode::Break);
    }

    #[test]
    fn badge_prefers_running_then_done_then_paused() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 60);
        p.start(t0);
        p.select(Mode::Break, t0 + s(100)); // Focus paused at 2300
        assert_eq!(p.badge(t0 + s(100)).map(|b| b.phase), Some(Phase::Paused));
        p.start(t0 + s(100));
        assert_eq!(p.badge(t0 + s(110)), Some(Badge { mode: Mode::Break, phase: Phase::Running, left_s: 50 }));
        p.tick(t0 + s(160));
        assert_eq!(p.badge(t0 + s(161)), Some(Badge { mode: Mode::Break, phase: Phase::Done, left_s: 0 }));
    }

    #[test]
    fn no_badge_when_all_ready() {
        let p = Pomo::new(2400, 600);
        assert_eq!(p.badge(Instant::now()), None);
    }

    #[test]
    fn needs_tick_only_while_running_or_done() {
        let t0 = Instant::now();
        let mut p = Pomo::new(60, 600);
        assert!(!p.needs_tick());
        p.start(t0);
        assert!(p.needs_tick());
        p.pause(t0 + s(5));
        assert!(!p.needs_tick());
        p.resume(t0 + s(5));
        p.tick(t0 + s(60));
        assert_eq!(p.phase(Mode::Focus), Phase::Done);
        assert!(p.needs_tick());
    }

    #[test]
    fn clock_text_pads() {
        assert_eq!(clock_text(0), "00:00");
        assert_eq!(clock_text(59), "00:59");
        assert_eq!(clock_text(5400), "90:00");
    }

    #[test]
    fn tooltip_texts() {
        let b = |mode, phase, left_s| Some(Badge { mode, phase, left_s });
        assert_eq!(tooltip(None), "To-do List");
        assert_eq!(tooltip(b(Mode::Focus, Phase::Running, 1499)), "To-do List · Focus 24:59");
        assert_eq!(tooltip(b(Mode::Break, Phase::Running, 501)), "To-do List · Break 08:21");
        assert_eq!(tooltip(b(Mode::Focus, Phase::Paused, 1122)), "To-do List · Focus paused 18:42");
        assert_eq!(tooltip(b(Mode::Focus, Phase::Done, 0)), "To-do List · Focus complete");
        assert_eq!(tooltip(b(Mode::Break, Phase::Done, 0)), "To-do List · Break over");
    }

    #[test]
    fn strip_texts() {
        let t = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(strip_text(Mode::Focus, 600, None), t("Focus complete", "Take a 10 min break?"));
        assert_eq!(strip_text(Mode::Break, 2400, None), t("Break over", "Back to focus for 40 min?"));
        assert_eq!(strip_text(Mode::Break, 2400, Some(1122)), t("Break over", "Back to focus? 18:42 left"));
        assert_eq!(strip_text(Mode::Focus, 600, Some(501)), t("Focus complete", "Take a break? 08:21 left"));
    }

    #[test]
    fn progress_runs_zero_to_one() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        assert_eq!(p.progress(Mode::Focus, t0), 0.0);
        p.start(t0);
        assert!((p.progress(Mode::Focus, t0 + s(1200)) - 0.5).abs() < 1e-6);
        p.tick(t0 + s(2400));
        assert_eq!(p.progress(Mode::Focus, t0 + s(2400)), 1.0);
    }

    #[test]
    fn done_for_counts_from_time_up() {
        let t0 = Instant::now();
        let p = focus_done(t0);
        assert_eq!(p.done_for(t0 + s(70)), Some(s(10)));
        assert_eq!(Pomo::new(2400, 600).done_for(t0), None);
    }

    #[test]
    fn start_from_done_restarts_that_mode() {
        // the panel shows a Done mode as ready to go again: Start runs it from its duration
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        p.start(t0 + s(65));
        assert_eq!(p.phase(Mode::Focus), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(65)), 60);
    }

    #[test]
    fn starting_from_the_panel_ends_time_up() {
        // Focus ran out with the panel open; the user starts Break there instead of on the strip
        let t0 = Instant::now();
        let mut p = focus_done(t0);
        p.select(Mode::Break, t0 + s(62));
        p.start(t0 + s(62));
        assert_eq!(p.phase(Mode::Focus), Phase::Ready);
        assert_eq!(p.done_for(t0 + s(63)), None);
        // a stray strip Start must not restart the break that already runs
        p.start_next(t0 + s(70));
        assert_eq!(p.left_secs(Mode::Break, t0 + s(70)), 600 - 8);
    }

    #[test]
    fn resuming_ends_time_up() {
        let t0 = Instant::now();
        let (mut p, end) = break_done_with_focus_paused(t0);
        p.select(Mode::Focus, end + s(1));
        p.resume(end + s(1));
        assert_eq!(p.phase(Mode::Break), Phase::Ready);
        assert_eq!(p.done_for(end + s(2)), None);
    }

    #[test]
    fn starting_one_pauses_the_other() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        p.start(t0);
        p.select(Mode::Break, t0 + s(5));
        p.start(t0 + s(6));
        assert_eq!(p.phase(Mode::Focus), Phase::Paused);
        assert_eq!(p.phase(Mode::Break), Phase::Running);
        assert_eq!(p.left_secs(Mode::Focus, t0 + s(60)), 2395);
    }

    #[test]
    fn nudge_keeps_seconds_and_clamps() {
        let t0 = Instant::now();
        let mut p = Pomo::new(1530, 600);
        p.nudge(1, t0);  assert_eq!(p.duration(Mode::Focus), 1590);
        let mut p = Pomo::new(5370, 600);
        p.nudge(1, t0);  assert_eq!(p.duration(Mode::Focus), 5400);
        let mut p = Pomo::new(90, 600);
        p.nudge(-1, t0); assert_eq!(p.duration(Mode::Focus), 60);
    }

    #[test]
    fn strip_text_shows_seconds_only_when_there_are_some() {
        let t = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(strip_text(Mode::Focus, 600, None), t("Focus complete", "Take a 10 min break?"));
        assert_eq!(strip_text(Mode::Focus, 450, None), t("Focus complete", "Take a 7:30 break?"));
        assert_eq!(strip_text(Mode::Break, 1530, None), t("Break over", "Back to focus for 25:30?"));
    }

    #[test]
    fn parse_duration_accepts_minutes_and_mm_ss() {
        assert_eq!(parse_duration("25"), Ok(Some(1500)));
        assert_eq!(parse_duration(" 25:30 "), Ok(Some(1530)));
        assert_eq!(parse_duration("25.30"), Ok(Some(1530)));
        assert_eq!(parse_duration(":45"), Ok(Some(45)));
        assert_eq!(parse_duration("0"), Ok(Some(0)));
        assert_eq!(parse_duration(""), Ok(None));
        assert_eq!(parse_duration("   "), Ok(None));
    }

    #[test]
    fn parse_duration_rejects_bad_text() {
        for bad in ["25:5", "25:75", "1:2:3", "abc", ":", "2a", "1000", "25:", "-5", "+5", "1.2.3"] {
            assert_eq!(parse_duration(bad), Err(()), "{bad}");
        }
    }

    #[test]
    fn typed_duration_is_clamped_and_only_set_while_idle() {
        let t0 = Instant::now();
        let mut p = Pomo::new(2400, 600);
        assert!(p.set_duration(7200));  assert_eq!(p.duration(Mode::Focus), 5400);
        assert!(p.set_duration(20));    assert_eq!(p.duration(Mode::Focus), 60);
        assert!(p.set_duration(1530));  assert_eq!(p.left_secs(Mode::Focus, t0), 1530);
        p.start(t0);
        assert!(!p.set_duration(600));  assert_eq!(p.duration(Mode::Focus), 1530);
    }

    #[test]
    fn typed_text_keeps_only_digits_and_separators() {
        assert_eq!(filter_typed("25:30"), "25:30");
        assert_eq!(filter_typed("2a5 m.3"), "25.3");
        assert_eq!(filter_typed("1234567"), "123456");
        assert_eq!(filter_typed("٣4"), "4");
    }
}
