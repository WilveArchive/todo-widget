//! Wiring between the Pomodoro rules (`pomo.rs`) and the window: callbacks, the tick timer,
//! and pushing the current state into Slint properties.

use crate::pomo::{self, Mode, Phase, Pomo, DONE_FOR};
use crate::{persist, retab, tray, win, AppWindow, Shared};
use slint::{ComponentHandle, Timer, TimerMode};
use std::time::{Duration, Instant};

thread_local! {
    /// Runs only while a clock runs or time-up shows (`Pomo::needs_tick`).
    static TICK: Timer = Timer::default();
}

fn mode_i(m: Mode) -> i32 {
    match m { Mode::Focus => 0, Mode::Break => 1 }
}
fn phase_i(p: Phase) -> i32 {
    match p { Phase::Ready => 0, Phase::Running => 1, Phase::Paused => 2, Phase::Done => 3 }
}
fn mode_of(i: i32) -> Mode {
    if i == 1 { Mode::Break } else { Mode::Focus }
}

/// The timer panel and Settings share the space under the header: opening one closes the other.
/// Returns (settings open, timer open) after toggling the timer panel (`toggle_pomo`) or Settings.
pub fn panels_after(toggle_pomo: bool, settings_open: bool, pomo_open: bool) -> (bool, bool) {
    if toggle_pomo {
        let pomo = !pomo_open;
        (settings_open && !pomo, pomo)
    } else {
        let settings = !settings_open;
        (settings, pomo_open && !settings)
    }
}

/// Time-up pulse: on for the first half of every second, for `DONE_FOR`.
pub fn pulse_at(done: bool, since_done: Duration) -> bool {
    done && since_done < DONE_FOR && (since_done.as_millis() / 500) % 2 == 0
}

fn has_done(p: &Pomo) -> bool {
    p.phase(Mode::Focus) == Phase::Done || p.phase(Mode::Break) == Phase::Done
}

/// Write the whole timer state into the window, and run the tick timer only while needed.
pub fn push(app: &Shared, ui: &AppWindow) {
    let now = Instant::now();
    let needs = {
        let st = app.borrow();
        let p = &st.pomo;
        let m = p.active;
        ui.set_pomo_mode(mode_i(m));
        // the panel shows a finished mode as ready to go again
        let (phase, secs) = match p.phase(m) {
            Phase::Done => (Phase::Ready, p.duration(m)),
            ph => (ph, p.left_secs(m, now)),
        };
        ui.set_pomo_phase(phase_i(phase));
        ui.set_pomo_secs(secs as i32);
        ui.set_pomo_dur(p.duration(m) as i32);
        ui.set_pomo_progress(p.progress(m, now));
        let b = p.badge(now);
        ui.set_pill_shown(b.is_some());
        ui.set_tab_timer(b.is_some());
        if let Some(b) = b {
            ui.set_pill_mode(mode_i(b.mode));
            ui.set_pill_phase(phase_i(b.phase));
            ui.set_pill_secs(b.left_s as i32);
            ui.set_tab_progress(p.progress(b.mode, now));
        }
        tray::set_tooltip(&pomo::tooltip(b));
        let done = [Mode::Focus, Mode::Break].into_iter().find(|m| p.phase(*m) == Phase::Done);
        let since = p.done_for(now);
        ui.set_pulse(pulse_at(since.is_some(), since.unwrap_or_default()));
        ui.set_strip_shown(done.is_some());
        if let Some(d) = done {
            let n = d.other();
            let paused = (p.phase(n) == Phase::Paused).then(|| p.left_secs(n, now));
            let (title, sub) = pomo::strip_text(d, p.duration(n), paused);
            ui.set_strip_mode(mode_i(d));
            ui.set_strip_title(title.into());
            ui.set_strip_sub(sub.into());
        }
        (p.needs_tick(), b.is_some())
    };
    let (needs, timer) = needs;
    retab(app, ui, timer);
    TICK.with(|t| {
        if needs && !t.running() {
            let (a, w) = (app.clone(), ui.as_weak());
            t.start(TimerMode::Repeated, Duration::from_millis(250), move || {
                let Some(ui) = w.upgrade() else { return };
                let finished = a.borrow_mut().pomo.tick(Instant::now());
                if finished.is_some() { win::notify_sound(); }
                push(&a, &ui);
            });
        } else if !needs && t.running() {
            t.stop();
        }
    });
}

/// Save the durations the clocks will use as "last used" (spec: remembered when started).
fn remember_durations(st: &mut crate::App) {
    st.board.settings.focus_secs = st.pomo.duration(Mode::Focus);
    st.board.settings.break_secs = st.pomo.duration(Mode::Break);
}

/// Start something (panel Start or strip Start), remember the durations, save, refresh.
fn start_with(app: &Shared, ui: &AppWindow, f: fn(&mut Pomo, Instant)) -> impl Fn() + 'static {
    let (a, w) = (app.clone(), ui.as_weak());
    move || {
        let Some(ui) = w.upgrade() else { return };
        win::stop_sound();
        {
            let mut st = a.borrow_mut();
            f(&mut st.pomo, Instant::now());
            remember_durations(&mut st);
        }
        persist(&a, &ui);
        push(&a, &ui);
    }
}

/// Callback that applies `f` to the clocks, then refreshes the window.
fn act(app: &Shared, ui: &AppWindow, f: fn(&mut Pomo, Instant)) -> impl Fn() + 'static {
    let (a, w) = (app.clone(), ui.as_weak());
    move || {
        f(&mut a.borrow_mut().pomo, Instant::now());
        if let Some(ui) = w.upgrade() { push(&a, &ui); }
    }
}

pub fn wire(ui: &AppWindow, app: &Shared) {
    ui.on_pomo_pause(act(app, ui, |p, now| p.pause(now)));
    ui.on_pomo_resume(act(app, ui, |p, now| p.resume(now)));
    ui.on_pomo_reset(act(app, ui, |p, _| p.reset()));
    ui.on_strip_start(start_with(app, ui, |p, now| p.start_next(now)));
    ui.on_strip_close(act(app, ui, |p, _| { win::stop_sound(); p.dismiss(); }));

    // Start: the duration used is the one to remember next time
    ui.on_pomo_start(start_with(app, ui, |p, now| p.start(now)));

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_select(move |i| {
        a.borrow_mut().pomo.select(mode_of(i), Instant::now());
        push(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_preset(move |min| {
        a.borrow_mut().pomo.preset(min.max(0) as u32);
        push(&a, &w.unwrap());
    });
    // minutes and seconds typed in the panel: true closes the boxes (applied, or both blank =
    // cancel), false keeps them open with the seconds marked invalid. Not saved here: Start remembers the duration, as for presets and − / +.
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_type(move |min, sec| match pomo::parse_parts(&min, &sec) {
        Ok(None) => true,
        Ok(Some(s)) => {
            a.borrow_mut().pomo.set_duration(s);
            push(&a, &w.unwrap());
            true
        }
        Err(()) => false,
    });
    ui.on_pomo_filter(|text| pomo::filter_part(&text).into());
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_nudge(move |d| {
        a.borrow_mut().pomo.nudge(d, Instant::now());
        push(&a, &w.unwrap());
    });

    // clock icon / capsule: opening the panel while time is up ends it and shows the next mode
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_toggle(move || {
        let ui = w.unwrap();
        let done = has_done(&a.borrow().pomo);
        if done { win::stop_sound(); }
        let (settings, pomo) = if done {
            a.borrow_mut().pomo.open_panel();
            (false, true)
        } else {
            panels_after(true, ui.get_settings_open(), ui.get_pomo_open())
        };
        ui.set_settings_open(settings);
        ui.set_pomo_open(pomo);
        push(&a, &ui);
    });
    let w = ui.as_weak();
    ui.on_settings_toggle(move || {
        let ui = w.unwrap();
        let (settings, pomo) = panels_after(false, ui.get_settings_open(), ui.get_pomo_open());
        ui.set_settings_open(settings);
        ui.set_pomo_open(pomo);
    });
    push(app, ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_start_remembers_the_duration_it_ran() {
        let p = std::env::temp_dir().join("todo-widget-test-never-written.json");
        let mut app = crate::App::new(crate::model::Board::sample(), crate::store::Saver::new(p, false));
        let t0 = Instant::now();
        app.pomo = Pomo::new(60, 600);
        app.pomo.select(Mode::Break, t0);
        app.pomo.preset(15);
        app.pomo.select(Mode::Focus, t0);
        app.pomo.start(t0);
        app.pomo.tick(t0 + Duration::from_secs(60));
        app.pomo.start_next(t0 + Duration::from_secs(61));
        remember_durations(&mut app);
        assert_eq!((app.board.settings.focus_secs, app.board.settings.break_secs), (60, 900));
    }

    #[test]
    fn pulse_flips_every_half_second_only_while_done() {
        let ms = Duration::from_millis;
        assert!(pulse_at(true, ms(0)));
        assert!(pulse_at(true, ms(499)));
        assert!(!pulse_at(true, ms(500)));
        assert!(pulse_at(true, ms(1000)));
        assert!(!pulse_at(true, Duration::from_secs(30)));
        assert!(!pulse_at(true, Duration::from_secs(31)));
        assert!(!pulse_at(false, ms(0)));
    }

    #[test]
    fn opening_one_panel_closes_the_other() {
        // (toggle the timer panel?, settings open, timer open) -> (settings open, timer open)
        assert_eq!(panels_after(true, true, false), (false, true));
        assert_eq!(panels_after(true, false, true), (false, false));
        assert_eq!(panels_after(false, false, true), (true, false));
        assert_eq!(panels_after(false, true, false), (false, false));
    }
}
