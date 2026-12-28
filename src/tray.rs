//! Notification-area icon. Left click toggles the widget; right click opens the menu
//! (Tampilkan widget, Jalankan saat Windows mulai, Keluar).

use crate::{apply_show, show_request, tray_click, win, AppWindow, Shared};
use slint::{ComponentHandle, Weak};
use std::{cell::RefCell, path::Path};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

/// The per-user autostart list; the value holds the quoted exe path.
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "TodoWidget";

struct Tray { icon: TrayIcon, autostart: CheckMenuItem, tip: String }

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static CTX: RefCell<Option<(Shared, Weak<AppWindow>)>> = const { RefCell::new(None) };
}

fn exe_value() -> Option<String> {
    std::env::current_exe().ok().map(|p| format!("\"{}\"", p.display()))
}

/// Only the real exe may move the autostart entry to where it runs from; a renamed copy
/// (a test build, a backup) must not take over the user's autostart.
fn follows_exe(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("todo-widget.exe"))
}

/// Add (on) or remove (off) this exe under `key`. False if the registry refused.
fn set_run(key: &str, name: &str, on: bool) -> bool {
    if on { exe_value().is_some_and(|v| win::reg_set(key, name, &v)) } else { win::reg_delete(key, name) }
}

/// Is the widget in the per-user autostart list?
pub fn autostart_enabled() -> bool {
    win::reg_get(RUN_KEY, RUN_NAME).is_some()
}

/// Turn autostart on/off (from the tray menu or Settings) and keep the menu check in step
/// with what the registry really holds. False if the registry refused.
pub fn set_autostart(on: bool) -> bool {
    let ok = set_run(RUN_KEY, RUN_NAME, on);
    let now = autostart_enabled();
    TRAY.with(|t| if let Some(t) = t.borrow().as_ref() { t.autostart.set_checked(now); });
    with_ctx(|_, ui| ui.set_st_autostart(now));
    ok
}

/// Put the icon in the tray. False if Windows refused (then "–" must not hide the widget).
pub fn install(app: &Shared, ui: &AppWindow) -> bool {
    // autostart on: keep it pointing at this exe, in case the exe was moved
    let current = win::reg_get(RUN_KEY, RUN_NAME);
    let real = std::env::current_exe().is_ok_and(|p| follows_exe(&p));
    if let (true, Some(c), Some(v)) = (real, &current, exe_value()) {
        if *c != v { win::reg_set(RUN_KEY, RUN_NAME, &v); }
    }

    let show = MenuItem::with_id("show", "Tampilkan widget", true, None);
    let autostart = CheckMenuItem::with_id("autostart", "Jalankan saat Windows mulai", true, current.is_some(), None);
    let quit = MenuItem::with_id("quit", "Keluar", true, None);
    let menu = Menu::new();
    if menu.append_items(&[&show, &autostart, &PredefinedMenuItem::separator(), &quit]).is_err() { return false; }
    let Ok(icon) = Icon::from_resource(1, None) else { return false }; // the exe's own icon
    let Ok(tray) = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("To-do List")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
    else { return false };

    CTX.with(|c| *c.borrow_mut() = Some((app.clone(), ui.as_weak())));
    TRAY.with(|t| *t.borrow_mut() = Some(Tray { icon: tray, autostart, tip: "To-do List".into() }));
    // handlers may be called from inside the Win32 message pump: hop onto the Slint loop
    TrayIconEvent::set_event_handler(Some(|e| { let _ = slint::invoke_from_event_loop(move || on_tray(e)); }));
    MenuEvent::set_event_handler(Some(|e| { let _ = slint::invoke_from_event_loop(move || on_menu(e)); }));
    true
}

fn tooltip_changed(last: &str, next: &str) -> bool { last != next }

/// Hover text of the icon (the Pomodoro time); Windows is only asked when the text changed.
pub fn set_tooltip(text: &str) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut() else { return };
        if !tooltip_changed(&t.tip, text) { return; }
        if t.icon.set_tooltip(Some(text)).is_ok() { t.tip = text.to_string(); }
    });
}

/// Take the icon out of the tray (on quit), so no dead icon lingers.
pub fn remove() {
    TRAY.with(|t| t.borrow_mut().take());
    CTX.with(|c| c.borrow_mut().take());
}

fn with_ctx(f: impl FnOnce(&Shared, &AppWindow)) {
    let ctx = CTX.with(|c| c.borrow().clone());
    if let Some((app, w)) = ctx { if let Some(ui) = w.upgrade() { f(&app, &ui); } }
}

fn place(app: &Shared) -> (bool, bool) {
    let st = app.borrow();
    (st.in_tray, st.hidden.is_some())
}

fn on_tray(e: TrayIconEvent) {
    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
        with_ctx(|app, ui| { let (t, h) = place(app); apply_show(app, ui, tray_click(t, h)); });
    }
}

fn on_menu(e: MenuEvent) {
    match e.id().as_ref() {
        "show" => with_ctx(|app, ui| { let (t, h) = place(app); apply_show(app, ui, show_request(t, h)); }),
        "autostart" => {
            // the menu already flipped the check; set_autostart puts it back if that failed
            let on = TRAY.with(|t| t.borrow().as_ref().map(|t| t.autostart.is_checked()));
            if let Some(on) = on { set_autostart(on); }
        }
        "quit" => with_ctx(|_, ui| ui.invoke_quit()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_real_exe_moves_the_autostart_entry() {
        assert!(follows_exe(Path::new("D:\\apps\\todo-widget.exe")));
        assert!(follows_exe(Path::new("C:\\x\\Todo-Widget.EXE")));
        assert!(!follows_exe(Path::new("C:\\Temp\\dbg.exe")));       // a test copy
        assert!(!follows_exe(Path::new("C:\\Temp\\todo-widget-2.exe")));
    }

    #[test]
    fn tooltip_only_set_when_changed() {
        assert!(!tooltip_changed("To-do List · Focus 24:59", "To-do List · Focus 24:59"));
        assert!(tooltip_changed("To-do List · Focus 24:59", "To-do List · Focus 24:58"));
        assert!(tooltip_changed("To-do List", "To-do List · Break 08:21"));
    }

    #[test]
    fn set_run_adds_and_removes_this_exe() {
        // a private test key, never the real Run key
        let key = format!("Software\\TodoWidgetTrayTest-{}", std::process::id());
        assert!(set_run(&key, RUN_NAME, true));
        assert_eq!(win::reg_get(&key, RUN_NAME), exe_value());
        assert!(set_run(&key, RUN_NAME, false));
        assert_eq!(win::reg_get(&key, RUN_NAME), None);
        win::reg_delete_key(&key);
    }
}
