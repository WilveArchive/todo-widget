//! Persistence: board.json in %APPDATA%\TodoWidget, written atomically and debounced.

use crate::model::{Board, Side, WindowState};
use crate::pomo::{self, Mode};
use slint::{Timer, TimerMode};
use std::{cell::RefCell, io, path::{Path, PathBuf}, rc::Rc, time::Duration};

pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("TodoWidget").join("board.json")
}

#[cfg(test)]
pub fn load(p: &Path) -> Board { load_checked(p).0 }

/// Returns the board and whether it is safe to save over `p`.
/// Missing file -> sample board. Corrupt file (bad UTF-8 or JSON) -> backed up as
/// `board.corrupt-<unix>.json`, then sample board. A file that cannot be read, or a
/// corrupt one whose backup fails, gives the sample board with saving disabled, so
/// the user's data is never overwritten (the app must always open).
pub fn load_checked(p: &Path) -> (Board, bool) {
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Board::sample(), true),
        Err(_) => return (Board::sample(), false),
    };
    match serde_json::from_slice::<Board>(&bytes) {
        Ok(mut b) => {
            let st = &mut b.settings;
            st.focus_secs = pomo::clamp_secs(Mode::Focus, st.focus_secs);
            st.break_secs = pomo::clamp_secs(Mode::Break, st.break_secs);
            (b, true)
        }
        Err(_) => {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let backed_up = std::fs::rename(p, p.with_file_name(format!("board.corrupt-{secs}.json"))).is_ok();
            (Board::sample(), backed_up)
        }
    }
}

/// Write to a temp file next to `p`, then rename over it: a crash never leaves a half file.
pub fn save_atomic(p: &Path, b: &Board) -> io::Result<()> {
    if let Some(dir) = p.parent() { std::fs::create_dir_all(dir)?; }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(b).map_err(io::Error::other)?)?;
    std::fs::rename(&tmp, p)
}

/// Window geometry worth saving; None while the native window does not exist yet (size 0).
pub fn geometry(pos: (i32, i32), size: (u32, u32), hidden: Option<Side>) -> Option<WindowState> {
    if size.0 == 0 || size.1 == 0 { return None; }
    Some(WindowState { x: pos.0, y: pos.1, w: size.0, h: size.1, hidden })
}

/// Top-left that keeps a window of `size` fully inside `area` (left, top, right, bottom).
pub fn clamp_into(pos: (i32, i32), size: (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32) {
    let x = pos.0.min(area.2 - size.0).max(area.0);
    let y = pos.1.min(area.3 - size.1).max(area.1);
    (x, y)
}

/// Size shrunk to fit `area`, then a top-left that keeps it fully inside.
pub fn fit_into(pos: (i32, i32), size: (i32, i32), area: (i32, i32, i32, i32)) -> ((i32, i32), (i32, i32)) {
    let size = (size.0.min(area.2 - area.0), size.1.min(area.3 - area.1));
    (clamp_into(pos, size, area), size)
}

/// Debounced saver: `touch` schedules a write 300 ms after the last change; `flush` writes now.
pub struct Saver {
    path: PathBuf,
    writable: bool,
    pending: Rc<RefCell<Option<Board>>>,
    timer: Timer,
}

impl Saver {
    /// `writable: false` turns every save into a no-op (see `load_checked`).
    pub fn new(path: PathBuf, writable: bool) -> Saver {
        Saver { path, writable, pending: Rc::new(RefCell::new(None)), timer: Timer::default() }
    }
    pub fn touch(&self, b: &Board) {
        if !self.writable { return; }
        *self.pending.borrow_mut() = Some(b.clone());
        let (pending, path) = (self.pending.clone(), self.path.clone());
        self.timer.start(TimerMode::SingleShot, Duration::from_millis(300), move || {
            if let Some(b) = pending.borrow_mut().take() { let _ = save_atomic(&path, &b); }
        });
    }
    pub fn flush(&self, b: &Board) {
        self.timer.stop();
        self.pending.borrow_mut().take();
        if self.writable { let _ = save_atomic(&self.path, b); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Board;
    use std::path::PathBuf;

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("todo-widget-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip() {
        let p = tmp_dir("rt").join("board.json");
        let mut b = Board::sample();
        b.sections[0].name = "Diubah".into();
        save_atomic(&p, &b).unwrap();
        assert_eq!(load(&p), b);
    }

    #[test]
    fn missing_gives_sample() {
        let p = tmp_dir("missing").join("board.json");
        assert_eq!(load(&p), Board::sample());
    }

    #[test]
    fn corrupt_is_backed_up() {
        let d = tmp_dir("corrupt");
        let p = d.join("board.json");
        std::fs::write(&p, "{oops").unwrap();
        assert_eq!(load(&p), Board::sample());
        let backups: Vec<_> = std::fs::read_dir(&d).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("board.corrupt-")).collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read_to_string(backups[0].path()).unwrap(), "{oops");
    }

    #[test]
    fn non_utf8_is_backed_up() {
        let d = tmp_dir("binary");
        let p = d.join("board.json");
        std::fs::write(&p, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
        let (b, writable) = load_checked(&p);
        assert_eq!((b, writable), (Board::sample(), true));
        let backups: Vec<_> = std::fs::read_dir(&d).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("board.corrupt-")).collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(backups[0].path()).unwrap(), [0xff, 0xfe, 0x00, 0x7b]);
    }

    #[test]
    fn utf8_bom_is_not_mistaken_for_corruption() {
        // Notepad and PowerShell may save JSON with a byte-order mark in front
        let d = tmp_dir("bom");
        let p = d.join("board.json");
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(serde_json::to_vec(&Board::sample()).unwrap());
        std::fs::write(&p, &bytes).unwrap();
        let (b, writable) = load_checked(&p);
        assert_eq!((b, writable), (Board::sample(), true));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no corrupt backup made");
    }

    #[test]
    fn old_board_gets_default_durations() {
        // a v0.1 board has settings without the Pomodoro durations
        let d = tmp_dir("olddur");
        let p = d.join("board.json");
        std::fs::write(&p, r#"{"sections":[],"next_id":1,"settings":{"style":"Matte","accent":16766474,"font":"M","window":null,"tray_hint_seen":true}}"#).unwrap();
        let (b, writable) = load_checked(&p);
        assert!(writable);
        assert_eq!((b.settings.focus_secs, b.settings.break_secs), (2400, 600));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no corrupt backup made");
    }

    #[test]
    fn stored_durations_are_clamped() {
        let p = tmp_dir("clampdur").join("board.json");
        std::fs::write(&p, r#"{"sections":[],"next_id":1,"settings":{"focus_secs":0,"break_secs":99999}}"#).unwrap();
        let b = load(&p);
        assert_eq!((b.settings.focus_secs, b.settings.break_secs), (60, 1800));
    }

    #[test]
    fn old_minute_fields_are_ignored() {
        // v0.2 before release stored minutes; those boards fall back to the defaults
        let p = tmp_dir("oldmin").join("board.json");
        std::fs::write(&p, r#"{"sections":[],"next_id":1,"settings":{"focus_min":25}}"#).unwrap();
        let b = load(&p);
        assert_eq!(b.settings.focus_secs, 2400);
    }

    #[test]
    fn unreadable_file_is_never_overwritten() {
        // a path that exists but cannot be read as a file (here: a directory)
        let d = tmp_dir("unreadable");
        let p = d.join("board.json");
        std::fs::create_dir_all(&p).unwrap();
        let (b, writable) = load_checked(&p);
        assert_eq!(b, Board::sample());
        assert!(!writable);
        let s = Saver::new(p.clone(), writable);
        s.flush(&b);
        assert!(p.is_dir());
    }

    #[test]
    fn atomic_leaves_no_tmp() {
        let d = tmp_dir("atomic");
        let p = d.join("board.json");
        save_atomic(&p, &Board::sample()).unwrap();
        save_atomic(&p, &Board::sample()).unwrap();
        let names: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["board.json"]);
    }

    #[test]
    fn geometry_ignores_unshown_window() {
        assert_eq!(geometry((0, 0), (0, 0), None), None);
        let g = geometry((10, 20), (400, 575), Some(crate::model::Side::Left)).unwrap();
        assert_eq!((g.x, g.y, g.w, g.h, g.hidden), (10, 20, 400, 575, Some(crate::model::Side::Left)));
    }

    #[test]
    fn fit_shrinks_then_clamps() {
        let area = (0, 0, 1920, 1040);
        assert_eq!(fit_into((5000, -300), (400, 575), area), ((1520, 0), (400, 575)));
        assert_eq!(fit_into((100, 100), (3000, 2000), area), ((0, 0), (1920, 1040)));
        let second = (1920, 0, 3840, 1040);
        assert_eq!(fit_into((100, 100), (400, 575), second), ((1920, 100), (400, 575)));
    }

    #[test]
    fn clamp_keeps_window_visible() {
        let area = (0, 0, 1920, 1040);
        assert_eq!(clamp_into((5000, -300), (400, 575), area), (1520, 0));
        assert_eq!(clamp_into((100, 100), (400, 575), area), (100, 100));
    }
}
