//! Windows-specific window behaviour: acrylic glass, rounded corners, monitor work area,
//! and animated window movement (used by hide-to-edge).

use crate::AppWindow;
use slint::{ComponentHandle, PhysicalPosition, Timer, TimerMode, Weak};
use std::{cell::RefCell, time::{Duration, Instant}};

pub use crate::model::Side;

/// (left, top, right, bottom) in physical pixels.
pub type Area = (i32, i32, i32, i32);

/// Edge closest to the window's centre within the monitor work area.
pub fn nearest_side(win_x: i32, win_w: i32, area: Area) -> Side {
    let centre = win_x + win_w / 2;
    if centre - area.0 <= area.2 - centre { Side::Left } else { Side::Right }
}

/// Logical distance from the window top to the centre of the card's hide tab.
const CARD_TAB_CY: f32 = 24.0;

/// Top of the edge tab (height `tab_h`) so it centres on the card's hide tab, kept inside `area`.
pub fn tab_y(win_y: i32, tab_h: i32, area: Area, scale: f32) -> i32 {
    (win_y + (CARD_TAB_CY * scale) as i32 - tab_h / 2).clamp(area.1, area.3 - tab_h)
}

/// Inverse of `tab_y`: where the widget (height `win_h`) reappears for a tab at `tab_y`.
pub fn widget_y_for_tab(tab_y: i32, tab_h: i32, win_h: i32, area: Area, scale: f32) -> i32 {
    (tab_y + tab_h / 2 - (CARD_TAB_CY * scale) as i32).clamp(area.1, (area.3 - win_h).max(area.1))
}

pub fn ease_in(t: f32) -> f32 { t * t * t }
pub fn ease_out(t: f32) -> f32 { 1.0 - (1.0 - t).powi(4) }

thread_local! {
    // only one window animation at a time; starting a new one cancels the old
    static ANIM: RefCell<Option<Timer>> = const { RefCell::new(None) };
}

/// Glide the window from `from` to `to` over `ms`, then run `done`.
pub fn animate_window(ui: Weak<AppWindow>, from: PhysicalPosition, to: PhysicalPosition, ms: u64,
                      ease: fn(f32) -> f32, done: Box<dyn FnOnce()>) {
    let start = Instant::now();
    let mut done = Some(done);
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(8), move || {
        let t = (start.elapsed().as_secs_f32() * 1000.0 / ms.max(1) as f32).min(1.0);
        let e = ease(t);
        if let Some(ui) = ui.upgrade() {
            let x = from.x as f32 + (to.x - from.x) as f32 * e;
            let y = from.y as f32 + (to.y - from.y) as f32 * e;
            ui.window().set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
        }
        if t >= 1.0 {
            ANIM.with(|a| if let Some(t) = a.borrow().as_ref() { t.stop() });
            if let Some(d) = done.take() { d(); }
        }
    });
    ANIM.with(|a| *a.borrow_mut() = Some(timer));
}

#[cfg(windows)]
fn hwnd(ui: &AppWindow) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = ui.window().window_handle();
    let h = handle.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get() as _),
        _ => None,
    }
}

/// Work area (screen minus taskbar) of the monitor the window is on.
#[cfg(windows)]
pub fn work_area(ui: &AppWindow) -> Area {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let fallback = (0, 0, 1920, 1040);
    let Some(h) = hwnd(ui) else { return fallback };
    unsafe {
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 { return fallback; }
        let r = mi.rcWork;
        (r.left, r.top, r.right, r.bottom)
    }
}

/// Work area of the monitor nearest to a screen point (used to place a restored window).
#[cfg(windows)]
pub fn work_area_at(x: i32, y: i32) -> Area {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 { return (0, 0, 1920, 1040); }
        let r = mi.rcWork;
        (r.left, r.top, r.right, r.bottom)
    }
}

/// Give unused pages back to Windows. The Save dialog maps ~40 MB of shell DLLs into the
/// process; they stay mapped after it closes. Trimming keeps the idle footprint small;
/// pages come back on demand if they are touched again.
#[cfg(windows)]
pub fn trim_memory() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
}

/// Local date and time: (year, month, day, hour, minute).
#[cfg(windows)]
pub fn local_now() -> (u16, u16, u16, u16, u16) {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

#[cfg(windows)]
pub fn apply_glass(ui: &AppWindow) { set_glass(ui, true); }

/// Acrylic + rounded window corners for the widget (`on`); plain transparent, square window
/// for the edge tab, so the tab draws its own shape flush against the screen edge.
/// 4 = acrylic (blur + grain, tinted), 3 = plain blur (tinted). See `set_glass`.
const GLASS_ACCENT: u32 = 4;
/// Tint behind our own panel colour, as 0xAABBGGRR.
const GLASS_TINT: u32 = 0x18_8C_6E_5A;

/// SetWindowCompositionAttribute(WCA_ACCENT_POLICY): undocumented but stable since Windows 10.
fn set_accent(h: windows_sys::Win32::Foundation::HWND, state: u32, tint: u32) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    #[repr(C)] struct Accent { state: u32, flags: u32, color: u32, anim: u32 }
    #[repr(C)] struct Data { attrib: u32, data: *mut core::ffi::c_void, size: usize }
    type Swca = unsafe extern "system" fn(windows_sys::Win32::Foundation::HWND, *mut Data) -> i32;
    unsafe {
        let user32 = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        if user32.is_null() { return; }
        let Some(f) = GetProcAddress(user32, c"SetWindowCompositionAttribute".as_ptr().cast()) else { return };
        let f: Swca = std::mem::transmute(f);
        // acrylic needs a non-zero alpha; blur draws the tint only with flag 2
        let mut accent = Accent { state, flags: if state == 3 { 2 } else { 0 }, color: tint, anim: 0 };
        let mut data = Data { attrib: 0x13, data: (&mut accent as *mut Accent).cast(), size: std::mem::size_of::<Accent>() };
        f(h, &mut data);
    }
}

#[cfg(windows)]
pub fn set_glass(ui: &AppWindow, on: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT,
        DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND};
    if let Some(h) = hwnd(ui) {
        // Not the Windows 11 system acrylic: that one turns into a flat colour whenever the
        // widget is not the active window, which for a widget is nearly always. The older
        // composition accent keeps the same glass whether or not it has focus.
        let none: u32 = 1; // DWMSBT_NONE
        unsafe { DwmSetWindowAttribute(h, 38 /* DWMWA_SYSTEMBACKDROP_TYPE */, &none as *const _ as *const _, 4); }
        if on { set_accent(h, GLASS_ACCENT, GLASS_TINT) } else { set_accent(h, 0, 0) }
    }
    if let Some(h) = hwnd(ui) {
        let val = if on { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        // Windows 11 draws a 1 px frame around every window; hide it for the tab
        let border: u32 = if on { DWMWA_COLOR_DEFAULT } else { DWMWA_COLOR_NONE };
        unsafe {
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &val as *const _ as *const _, 4);
            DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &border as *const _ as *const _, 4);
        }
    }
}

/// Held for the life of the process; another `single_instance` with the same name fails meanwhile.
/// Also owns an event the later launches set to ask this instance to show itself.
pub struct InstanceGuard { mutex: windows_sys::Win32::Foundation::HANDLE, show: windows_sys::Win32::Foundation::HANDLE }

impl InstanceGuard {
    /// True once per request from a second launch.
    pub fn take_show(&self) -> bool {
        use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
        unsafe { WaitForSingleObject(self.show, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) { unsafe { windows_sys::Win32::Foundation::CloseHandle(self.mutex); windows_sys::Win32::Foundation::CloseHandle(self.show); } }
}

/// Named mutex: None when another process (or guard) already holds `name`; in that case the
/// holder is asked to show itself (`take_show`).
pub fn single_instance(name: &str) -> Option<InstanceGuard> {
    use windows_sys::Win32::{Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS}, System::Threading::{CreateEventW, CreateMutexW, SetEvent}};
    let wide = |n: &str| -> Vec<u16> { n.encode_utf16().chain(std::iter::once(0)).collect() };
    let (m, e) = (wide(name), wide(&format!("{name}-show")));
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, m.as_ptr());
        if mutex.is_null() { return None; }
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        let show = CreateEventW(std::ptr::null(), 0, 0, e.as_ptr()); // auto-reset; opens the existing one
        if taken {
            if !show.is_null() { SetEvent(show); CloseHandle(show); }
            CloseHandle(mutex);
            return None;
        }
        if show.is_null() { CloseHandle(mutex); return None; }
        Some(InstanceGuard { mutex, show })
    }
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

/// The time-up sound, built once: Windows' own "Notify System Generic" (read from
/// %WINDIR%\Media, not shipped with the app) a little louder (×1.6, its peak is ~32%),
/// played twice. None if it is missing.
fn chime() -> Option<&'static [u8]> {
    static CHIME: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    CHIME.get_or_init(|| {
        let dir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let wav = std::fs::read(std::path::Path::new(&dir).join("Media").join("Windows Notify System Generic.wav")).ok()?;
        crate::chime::louder_repeated(&wav, 1.6, 2, 400)
    }).as_deref()
}

/// Pomodoro time-up: the alarm above, without blocking. Without it, the Windows notification
/// sound, then the asterisk sound, then the default beep.
pub fn notify_sound() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    let hmod = std::ptr::null_mut();
    unsafe {
        // SND_MEMORY reads the buffer while it plays: it lives in a static, so it outlives the sound
        if let Some(buf) = chime() {
            if PlaySoundW(buf.as_ptr().cast(), hmod, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) != 0 { return; }
        }
        if PlaySoundW(wide("SystemNotification").as_ptr(), hmod, SND_ALIAS | SND_ASYNC | SND_NODEFAULT) == 0 {
            PlaySoundW(wide("SystemAsterisk").as_ptr(), hmod, SND_ALIAS | SND_ASYNC);
        }
    }
}

/// Cut the time-up sound short: the user has answered it.
pub fn stop_sound() {
    use windows_sys::Win32::Media::Audio::PlaySoundW;
    unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0); }
}

/// String value `name` under HKEY_CURRENT_USER\`key`, if present.
pub fn reg_get(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let (k, n) = (wide(key), wide(name));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    if r != 0 { return None; }
    let chars = (len as usize / 2).saturating_sub(1); // drop the terminating NUL
    Some(String::from_utf16_lossy(&buf[..chars]))
}

/// Write string value `name` under HKEY_CURRENT_USER\`key` (the key is created if needed).
pub fn reg_set(key: &str, name: &str, value: &str) -> bool {
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let (k, n, v) = (wide(key), wide(name), wide(value));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) == 0 }
}

/// Remove value `name` under HKEY_CURRENT_USER\`key`; true if it is gone afterwards.
pub fn reg_delete(key: &str, name: &str) -> bool {
    use windows_sys::Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER}};
    let (k, n) = (wide(key), wide(name));
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) };
    r == 0 || r == ERROR_FILE_NOT_FOUND
}

#[cfg(test)]
pub fn reg_delete_key(key: &str) {
    use windows_sys::Win32::System::Registry::{RegDeleteKeyW, HKEY_CURRENT_USER};
    let k = wide(key);
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, k.as_ptr()); }
}

/// Keep the widget off the taskbar (and Alt+Tab): mark it a tool window. The taskbar only
/// re-reads the style when the window is shown again, so hide and show it once.
pub fn set_tool_window(ui: &AppWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
    let Some(h) = hwnd(ui) else { return };
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let want = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        if want == ex { return; }
        ShowWindow(h, SW_HIDE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, want);
        ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}

/// Hide or show the native window without telling Slint (Slint would end the app when its
/// last window is hidden).
pub fn set_visible(ui: &AppWindow, on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
    if let Some(h) = hwnd(ui) { unsafe { ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } }
    if on { ui.window().request_redraw(); }
}

/// Bring the widget to the front, keeping it always-on-top (app.slint sets always-on-top).
pub fn raise(ui: &AppWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE};
    if let Some(h) = hwnd(ui) {
        unsafe { SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_refused_until_first_ends() {
        let name = format!("Local\\TodoWidgetTest-{}", std::process::id());
        let first = single_instance(&name);
        assert!(first.is_some());
        assert!(single_instance(&name).is_none());
        drop(first);
        assert!(single_instance(&name).is_some());
    }

    #[test]
    fn autostart_value_roundtrip() {
        // a private test key, never the real Run key
        let key = format!("Software\\TodoWidgetTest-{}", std::process::id());
        assert_eq!(reg_get(&key, "TodoWidget"), None);
        assert!(reg_set(&key, "TodoWidget", "\"C:\\x y\\todo-widget.exe\""));
        assert_eq!(reg_get(&key, "TodoWidget").as_deref(), Some("\"C:\\x y\\todo-widget.exe\""));
        assert!(reg_delete(&key, "TodoWidget"));
        assert_eq!(reg_get(&key, "TodoWidget"), None);
        reg_delete_key(&key);
    }

    #[test]
    fn second_launch_asks_the_first_to_show_itself() {
        let name = format!("Local\\TodoWidgetTest2-{}", std::process::id());
        let first = single_instance(&name).unwrap();
        assert!(!first.take_show());
        assert!(single_instance(&name).is_none());
        assert!(first.take_show());
        assert!(!first.take_show(), "one request is consumed once");
    }

    #[test]
    fn nearest_side_by_window_centre() {
        let area = (0, 0, 1920, 1040);
        assert_eq!(nearest_side(100, 400, area), Side::Left);
        assert_eq!(nearest_side(1500, 400, area), Side::Right);
        // second monitor to the right
        assert_eq!(nearest_side(2000, 400, (1920, 0, 3840, 1040)), Side::Left);
    }

    #[test]
    fn edge_tab_lines_up_with_card_tab() {
        let area = (0, 0, 1920, 1040);
        // card tab centre is 24 logical px below the window top; edge tab (84 px) centres on it
        assert_eq!(tab_y(500, 84, area, 1.0), 500 + 24 - 42);
        assert_eq!(tab_y(500, 105, area, 1.25), 500 + 30 - 52);
        // never leaves the work area
        assert_eq!(tab_y(-200, 84, area, 1.0), 0);
        assert_eq!(tab_y(1030, 84, area, 1.0), 1040 - 84);
    }

    #[test]
    fn dragged_tab_moves_where_widget_reappears() {
        let area = (0, 0, 1920, 1040);
        // inverse of tab_y
        assert_eq!(widget_y_for_tab(tab_y(300, 84, area, 1.0), 84, 460, area, 1.0), 300);
        // tab dragged near the bottom: widget is kept fully on screen
        assert_eq!(widget_y_for_tab(950, 84, 460, area, 1.0), 1040 - 460);
        assert_eq!(widget_y_for_tab(0, 84, 460, area, 1.0), 0 + 42 - 24);
        // widget taller than the screen: pinned to the top
        assert_eq!(widget_y_for_tab(500, 84, 2000, area, 1.0), 0);
    }

    #[test]
    fn ease_curves_hit_endpoints() {
        for f in [ease_in as fn(f32) -> f32, ease_out] {
            assert_eq!(f(0.0), 0.0);
            assert!((f(1.0) - 1.0).abs() < 1e-6);
        }
        assert!(ease_out(0.25) > 0.25 && ease_in(0.25) < 0.25);
    }
}
