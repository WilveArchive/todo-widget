//! Wiring between the Pomodoro rules (`pomo.rs`) and the window: callbacks, the tick timer,
//! and pushing the current state into Slint properties.

use crate::pomo::{Mode, Phase, Pomo};
use crate::{persist, AppWindow, Shared};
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
        ui.set_pomo_phase(phase_i(p.phase(m)));
        ui.set_pomo_secs(p.left_secs(m, now) as i32);
        ui.set_pomo_min(p.minutes(m) as i32);
        ui.set_pomo_progress(p.progress(m, now));
        let b = p.badge(now);
        ui.set_pill_shown(b.is_some());
        if let Some(b) = b {
            ui.set_pill_mode(mode_i(b.mode));
            ui.set_pill_phase(phase_i(b.phase));
            ui.set_pill_secs(b.left_s as i32);
        }
        p.needs_tick()
    };
    TICK.with(|t| {
        if needs && !t.running() {
            let (a, w) = (app.clone(), ui.as_weak());
            t.start(TimerMode::Repeated, Duration::from_millis(250), move || {
                let Some(ui) = w.upgrade() else { return };
                a.borrow_mut().pomo.tick(Instant::now());
                push(&a, &ui);
            });
        } else if !needs && t.running() {
            t.stop();
        }
    });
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

    // Start: the duration used is the one to remember next time
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_pomo_start(move || {
        let ui = w.unwrap();
        {
            let mut st = a.borrow_mut();
            st.pomo.start(Instant::now());
            let (f, b) = (st.pomo.minutes(Mode::Focus), st.pomo.minutes(Mode::Break));
            st.board.settings.focus_min = f;
            st.board.settings.break_min = b;
        }
        persist(&a, &ui);
        push(&a, &ui);
    });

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
    fn opening_one_panel_closes_the_other() {
        // (toggle the timer panel?, settings open, timer open) -> (settings open, timer open)
        assert_eq!(panels_after(true, true, false), (false, true));
        assert_eq!(panels_after(true, false, true), (false, false));
        assert_eq!(panels_after(false, false, true), (true, false));
        assert_eq!(panels_after(false, true, false), (false, false));
    }
}
