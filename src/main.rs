#![windows_subsystem = "windows"]

mod chime;
mod export;
mod layout;
mod model;
mod pomo;
mod pomo_ui;
mod slots;
mod store;
mod tray;
mod win;

use layout::{layout, Metrics, RowKey};
use model::{Board, FontSize, NewKind, SectionId, SectionKind, Style, TaskId, WindowState, ACCENTS};
use store::Saver;
use slint::{ComponentHandle, Model, ModelRc, PhysicalPosition, PhysicalSize, Timer, TimerMode, VecModel, Weak};
use slots::SlotMap;
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

slint::include_modules!();

/// A task being dragged by its grip.
struct TaskDrag { task: TaskId, offset: f32, hover: Option<SectionId>, timer: Option<Timer> }

/// Controller: owns the board and keeps the Slint row model in sync with `layout()`.
struct App {
    board: Board,
    slots: SlotMap,
    model: Rc<VecModel<RowData>>,
    metrics: Metrics,
    note_h: HashMap<SectionId, f32>,
    /// Task whose inline editor wraps over several lines, and the height it wants.
    edit_h: Option<(TaskId, f32)>,
    drag: Option<TaskDrag>,
    sec_drag: Option<(SectionId, f32)>,
    /// Window position/size and edge while collapsed to the edge tab.
    hidden: Option<Hidden>,
    /// A hide/reveal slide is running: ignore further hide/reveal requests.
    moving: bool,
    /// Hidden with "–": the window is off, only the tray icon is left.
    in_tray: bool,
    /// The tray icon exists; without it "–" quits instead of hiding.
    tray_ok: bool,
    saver: Saver,
    /// Focus / Break clocks (never saved; only their durations are, in `board.settings`).
    pomo: pomo::Pomo,
}

/// What showing/hiding the widget should do, from where it is now.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Show { ToTray, FromTray, Reveal, Raise }

/// Left click on the tray icon: toggle between on screen and in the tray.
fn tray_click(in_tray: bool, tab: bool) -> Show {
    if in_tray { Show::FromTray } else if tab { Show::Reveal } else { Show::ToTray }
}

/// What "–" does.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Minus { Quit, Hint, Hide }

/// "–": without a tray icon there is nowhere to hide, so it quits; the first time, it first
/// says where the widget goes (friends would otherwise think it closed).
fn minus_action(tray_ok: bool, hint_seen: bool) -> Minus {
    match (tray_ok, hint_seen) { (false, _) => Minus::Quit, (true, false) => Minus::Hint, (true, true) => Minus::Hide }
}

/// "Tampilkan widget" or a second launch: always end up on screen.
fn show_request(in_tray: bool, tab: bool) -> Show {
    match tray_click(in_tray, tab) { Show::ToTray => Show::Raise, s => s }
}

/// Carry out a show/hide decision on the real window.
fn apply_show(app: &Shared, ui: &AppWindow, s: Show) {
    match s {
        Show::ToTray => {
            if app.borrow().moving { return; }
            persist(app, ui);
            win::set_visible(ui, false);
            app.borrow_mut().in_tray = true;
        }
        Show::FromTray => {
            win::set_visible(ui, true);
            app.borrow_mut().in_tray = false;
            win::raise(ui);
        }
        Show::Reveal => ui.invoke_reveal(),
        Show::Raise => win::raise(ui),
    }
}

#[derive(Clone, Copy)]
struct Hidden { side: win::Side, pos: PhysicalPosition, size: PhysicalSize }

type Shared = Rc<RefCell<App>>;

impl App {
    fn new(board: Board, saver: Saver) -> App {
        let pomo = pomo::Pomo::new(board.settings.focus_secs, board.settings.break_secs);
        App {
            board,
            slots: SlotMap::default(),
            model: Rc::new(VecModel::default()),
            metrics: Metrics::for_font(13.0),
            note_h: HashMap::new(),
            edit_h: None,
            drag: None,
            sec_drag: None,
            hidden: None,
            moving: false,
            in_tray: false,
            tray_ok: false,
            saver,
            pomo,
        }
    }

    /// Recompute layout and push every changed row into the model.
    /// Returns content height and the slots of rows that just appeared (placed hidden, to fade in).
    fn sync(&mut self) -> (f32, Vec<(usize, bool)>) {
        let mut fresh = Vec::new();
        let (places, height) = layout(&self.board, &self.metrics, &self.note_h, self.edit_h);
        let mut live = vec![false; 0];
        for p in &places {
            let is_new = self.slots.slot_of(p.key).is_none();
            let slot = self.slots.slot(p.key);
            while self.model.row_count() < self.slots.len() { self.model.push(RowData::default()); }
            if live.len() < self.slots.len() { live.resize(self.slots.len(), false); }
            live[slot] = true;
            let mut row = self.row_for(p.key, p.y, p.shown);
            if is_new {
                // A slot may be reused from a deleted row. Show an empty row (kind -1) for one
                // frame so Slint drops the old row's widgets (stale text field, no autofocus);
                // `reveal` then puts the real row in.
                row = RowData { kind: -1, y: row.y, h: row.h, sec: row.sec, instant: true, shown: false, ..Default::default() };
                fresh.push((slot, p.shown));
            }
            if self.model.row_data(slot).as_ref() != Some(&row) { self.model.set_row_data(slot, row); }
        }
        // rows whose key vanished (deleted): hide and free the slot for reuse
        for slot in 0..self.slots.len() {
            if !live.get(slot).copied().unwrap_or(false) {
                if let Some(k) = self.slots.key(slot) { self.slots.release(k); }
                let mut r = self.model.row_data(slot).unwrap_or_default();
                if r.shown { r.shown = false; self.model.set_row_data(slot, r); }
            }
        }
        (height, fresh)
    }

    fn row_for(&self, key: RowKey, y: f32, shown: bool) -> RowData {
        let m = &self.metrics;
        let sec_idx = |s: SectionId| self.board.sections.iter().position(|x| x.id == s).unwrap_or(0) as i32;
        let mut r = RowData { y, shown, ..Default::default() };
        match key {
            RowKey::Header(s) => {
                let sec = self.board.section(s).unwrap();
                r.kind = 0; r.id = s as i32; r.h = m.header; r.text = sec.name.clone().into();
                r.open = sec.open; r.sec = sec_idx(s);
                r.count = sec.tasks().iter().filter(|t| !t.done).count() as i32;
                r.notes = !sec.is_todo();
            }
            RowKey::Task(t) => {
                let s = self.board.section_of(t).unwrap();
                let task = self.board.section(s).unwrap().tasks().iter().find(|x| x.id == t).unwrap();
                r.kind = 1; r.id = t as i32; r.h = layout::task_h(m, t, self.edit_h); r.text = task.text.clone().into();
                r.done = task.done; r.sec = sec_idx(s);
            }
            RowKey::DoneLabel(s) => {
                r.kind = 2; r.id = s as i32; r.h = m.label; r.sec = sec_idx(s);
                r.count = self.board.section(s).unwrap().tasks().iter().filter(|t| t.done).count() as i32;
            }
            RowKey::AddRow(s) => { r.kind = 3; r.id = s as i32; r.h = m.add; r.sec = sec_idx(s); }
            RowKey::Note(s) => {
                r.kind = 4; r.id = s as i32; r.sec = sec_idx(s);
                r.h = self.note_h.get(&s).copied().unwrap_or(m.default_note());
                if let Some(SectionKind::Notes { body }) = self.board.section(s).map(|x| &x.kind) {
                    r.text = body.clone().into();
                }
            }
            RowKey::NewSection => { r.kind = 5; r.h = layout::NEW_SECTION_H; r.sec = -1; }
        }
        r
    }

    /// Second frame of new rows from `sync`: put the real row in and fade it in where it sits.
    fn reveal(&self, fresh: &[(usize, bool)]) {
        for &(slot, shown) in fresh {
            let (Some(key), Some(cur)) = (self.slots.key(slot), self.model.row_data(slot)) else { continue };
            if cur.kind != -1 { continue; } // a later sync already filled it
            let r = self.row_for(key, cur.y, shown);
            self.model.set_row_data(slot, r);
        }
    }

    /// None while the row is gone (e.g. deleted a moment ago while a drag is still running).
    fn row_y(&self, key: RowKey) -> Option<f32> {
        self.model.row_data(self.slots.slot_of(key)?).map(|r| r.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let p = std::env::temp_dir().join("todo-widget-test-never-written.json");
        App::new(Board::sample(), Saver::new(p, false))
    }

    #[test]
    fn tray_left_click_toggles() {
        assert_eq!(tray_click(false, false), Show::ToTray);   // card on screen -> tray
        assert_eq!(tray_click(true, false), Show::FromTray);  // in tray -> back
        assert_eq!(tray_click(false, true), Show::Reveal);    // edge tab -> reveal
    }

    #[test]
    fn minus_explains_the_tray_once() {
        assert_eq!(minus_action(true, false), Minus::Hint);   // first time: say where it goes
        assert_eq!(minus_action(true, true), Minus::Hide);    // after that: straight to the tray
        assert_eq!(minus_action(false, false), Minus::Quit);  // no tray icon: nowhere to hide
        assert_eq!(minus_action(false, true), Minus::Quit);
    }

    #[test]
    fn tab_is_tall_only_with_a_timer() {
        assert_eq!(tab_size(false), (18.0, 84.0));
        assert_eq!(tab_size(true), (24.0, 118.0));
    }

    #[test]
    fn show_request_never_hides() {
        assert_eq!(show_request(false, false), Show::Raise);
        assert_eq!(show_request(true, false), Show::FromTray);
        assert_eq!(show_request(false, true), Show::Reveal);
    }

    #[test]
    fn row_y_of_a_vanished_row_is_none() {
        let mut a = app();
        a.sync();
        let s = a.board.sections.iter().find(|x| x.is_todo() && !x.tasks().is_empty()).unwrap().id;
        let t = a.board.section(s).unwrap().tasks()[0].id;
        assert!(a.row_y(RowKey::Task(t)).is_some());
        a.board.delete_task(t);
        a.sync();
        assert_eq!(a.row_y(RowKey::Task(t)), None);
    }

    #[test]
    fn reused_slot_is_blanked_before_it_shows() {
        let mut a = app();
        a.sync();
        let s = a.board.sections.iter().find(|x| x.is_todo() && x.open && !x.tasks().is_empty()).unwrap().id;
        let old = a.board.section(s).unwrap().tasks()[0].id;
        let old_slot = a.slots.slot_of(RowKey::Task(old)).unwrap();
        a.board.delete_task(old);
        a.sync();
        let new = a.board.add_task(s, "Baru").unwrap();
        let (_, fresh) = a.sync();
        let slot = a.slots.slot_of(RowKey::Task(new)).unwrap();
        assert_eq!(slot, old_slot, "test needs the freed slot to be reused");
        // first frame: an empty row, so the old row's text field is thrown away
        let r = a.model.row_data(slot).unwrap();
        assert_eq!((r.kind, r.shown), (-1, false));
        // next frame: the real row fades in
        a.reveal(&fresh);
        let r = a.model.row_data(slot).unwrap();
        assert_eq!((r.kind, r.text.as_str(), r.shown), (1, "Baru", true));
    }
}

fn refresh(app: &Shared, ui: &AppWindow) {
    let (h, fresh) = app.borrow_mut().sync();
    ui.set_content_height(h);
    persist(app, ui);
    if !fresh.is_empty() {
        // next frame: fade the new rows in where they already sit
        let a = app.clone();
        Timer::single_shot(Duration::from_millis(16), move || a.borrow().reveal(&fresh));
    }
}

/// Record the window geometry into the board and schedule a debounced save.
fn persist(app: &Shared, ui: &AppWindow) {
    let mut st = app.borrow_mut();
    let ws = match st.hidden {
        Some(h) => store::geometry((h.pos.x, h.pos.y), (h.size.width, h.size.height), Some(h.side)),
        None => {
            let (p, sz) = (ui.window().position(), ui.window().size());
            store::geometry((p.x, p.y), (sz.width, sz.height), None)
        }
    };
    if let Some(ws) = ws { st.board.settings.window = Some(ws); }
    st.saver.touch(&st.board);
}

/// Put the window back where it was last time, kept inside the nearest monitor's work area.
fn restore_window(ui: &AppWindow, ws: WindowState) {
    let area = win::work_area_at(ws.x + ws.w as i32 / 2, ws.y + ws.h as i32 / 2);
    let ((x, y), (w, h)) = store::fit_into((ws.x, ws.y), (ws.w as i32, ws.h as i32), area);
    ui.window().set_size(PhysicalSize::new(w as u32, h as u32));
    ui.window().set_position(PhysicalPosition::new(x, y));
}

fn key_of(app: &Shared, slot: i32) -> Option<RowKey> {
    app.borrow().slots.key(slot as usize)
}

fn main() -> Result<(), slint::PlatformError> {
    // a second copy would save over the first one's board: just leave
    let Some(instance) = win::single_instance("Local\\TodoWidget") else { return Ok(()) };
    let ui = AppWindow::new()?;
    let path = store::path();
    let (board, writable) = store::load_checked(&path);
    let app: Shared = Rc::new(RefCell::new(App::new(board, Saver::new(path, writable))));
    let saved = app.borrow().board.settings.window; // read before anything can overwrite it
    ui.set_rows(ModelRc::from(app.borrow().model.clone()));
    refresh(&app, &ui);

    apply_settings(&app, &ui);
    wire_settings(&ui, &app);
    wire_export(&ui, &app);
    wire_list(&ui, &app);
    wire_task_drag(&ui, &app);
    wire_section_drag(&ui, &app);
    wire_window(&ui, &app);
    wire_hide(&ui, &app);
    pomo_ui::wire(&ui, &app);

    if let Some(ws) = saved { restore_window(&ui, ws); }
    ui.show()?;
    // the native window only exists once the event loop runs
    let ui_w = ui.as_weak();
    let app_t = app.clone();
    Timer::single_shot(Duration::from_millis(30), move || {
        let Some(ui) = ui_w.upgrade() else { return };
        win::set_tool_window(&ui); // no taskbar button
        win::apply_glass(&ui);
        let ok = tray::install(&app_t, &ui);
        app_t.borrow_mut().tray_ok = ok;
        if let Some(ws) = saved {
            restore_window(&ui, ws); // again, now that the native window exists
            if let Some(side) = ws.hidden { start_as_tab(&app_t, &ui, side); }
        }
    });
    // a second launch asks us to show ourselves: reveal from the edge, or come to the front
    let (a, w) = (app.clone(), ui.as_weak());
    let show_poll = Timer::default();
    show_poll.start(TimerMode::Repeated, Duration::from_millis(400), move || {
        if !instance.take_show() { return; }
        let Some(ui) = w.upgrade() else { return };
        let (t, h) = (a.borrow().in_tray, a.borrow().hidden.is_some());
        apply_show(&a, &ui, show_request(t, h));
    });
    slint::run_event_loop()?;
    tray::remove();
    let st = app.borrow();
    st.saver.flush(&st.board);
    Ok(())
}

fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Push the board's settings into the theme and the settings panel, and relayout for the font.
fn apply_settings(app: &Shared, ui: &AppWindow) {
    let st = app.borrow().board.settings.clone();
    let theme = ui.global::<Theme>();
    let style = match st.style { Style::Frosted => 0, Style::Matte => 1, Style::Classic => 2 };
    let font = FontSize::ALL.iter().position(|f| *f == st.font).unwrap_or(1) as i32;
    let accent = ACCENTS.iter().position(|a| *a == st.accent).unwrap_or(0) as i32;
    theme.set_style(style);
    theme.set_accent(rgb(st.accent));
    theme.set_fs(st.font.px());
    ui.set_st_style(style);
    ui.set_st_font(font);
    ui.set_st_accent(accent);
    ui.set_accents(ModelRc::new(VecModel::from(ACCENTS.iter().map(|c| rgb(*c)).collect::<Vec<_>>())));
    app.borrow_mut().metrics = Metrics::for_font(st.font.px());
    refresh(app, ui);
}

/// Settings -> "Export ke Markdown": save dialog, write the file, show the result for 2 s.
fn wire_export(ui: &AppWindow, app: &Shared) {
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_export_md(move || {
        let ui = w.unwrap();
        let (y, mo, d, h, mi) = win::local_now();
        let Some(path) = rfd::FileDialog::new()
            .set_parent(&ui.window().window_handle())
            .set_file_name(export::file_name(y, mo, d))
            .add_filter("Markdown", &["md"])
            .save_file()
        else { win::trim_memory(); return }; // cancelled
        let path = export::with_md(path);
        let text = export::to_markdown(&a.borrow().board, &format!("{d:02}-{mo:02}-{y} {h:02}:{mi:02}"));
        let ok = std::fs::write(&path, text).is_ok();
        win::trim_memory();
        ui.set_export_failed(!ok);
        ui.set_export_status(if ok { "Tersimpan" } else { "Gagal menyimpan" }.into());
        let w = w.clone();
        Timer::single_shot(Duration::from_secs(2), move || {
            if let Some(ui) = w.upgrade() { ui.set_export_status("".into()); ui.set_export_failed(false); }
        });
    });
}

fn wire_settings(ui: &AppWindow, app: &Shared) {
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_style_picked(move |i| {
        a.borrow_mut().board.settings.style = [Style::Frosted, Style::Matte, Style::Classic][i as usize];
        apply_settings(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_font_picked(move |i| {
        a.borrow_mut().board.settings.font = FontSize::ALL[i as usize];
        apply_settings(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_accent_picked(move |i| {
        a.borrow_mut().board.settings.accent = ACCENTS[i as usize];
        apply_settings(&a, &w.unwrap());
    });
    // autostart lives in the registry, not the board; shown the same in the tray menu
    ui.set_st_autostart(tray::autostart_enabled());
    let w = ui.as_weak();
    ui.on_autostart_toggled(move |on| {
        tray::set_autostart(on);
        w.unwrap().set_st_autostart(tray::autostart_enabled());
    });
}

fn wire_list(ui: &AppWindow, app: &Shared) {
    // check / uncheck: radio fill + strike animate in place, then the row glides to its new spot
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_toggle(move |slot| {
        let Some(RowKey::Task(t)) = key_of(&a, slot) else { return };
        let done = a.borrow_mut().board.toggle_done(t);
        {
            let s = a.borrow();
            let mut r = s.model.row_data(slot as usize).unwrap();
            r.done = done;
            s.model.set_row_data(slot as usize, r);
        }
        let (a, w) = (a.clone(), w.clone());
        Timer::single_shot(Duration::from_millis(if done { 320 } else { 60 }), move || {
            if let Some(ui) = w.upgrade() { refresh(&a, &ui); }
        });
    });

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_toggle_section(move |slot| {
        let Some(RowKey::Header(s)) = key_of(&a, slot) else { return };
        {
            let mut st = a.borrow_mut();
            let open = !st.board.section(s).unwrap().open;
            st.board.set_open(s, open);
        }
        refresh(&a, &w.unwrap());
    });

    // "+ Section baru" -> [To-do]/[Catatan]: append it open, switch to Edit with its name
    // focused and selected, and scroll to the end so it is in view
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_new_section(move |k| {
        let ui = w.unwrap();
        let kind = if k == 1 { NewKind::Notes } else { NewKind::Todo };
        let id = a.borrow_mut().board.add_section(kind, "");
        ui.set_focus_sec(id as i32);
        ui.set_editing(true);
        refresh(&a, &ui);
        let w = w.clone();
        Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(ui) = w.upgrade() { smooth_scroll_to_end(&ui); }
        });
        let w = ui.as_weak();
        Timer::single_shot(Duration::from_millis(600), move || {
            if let Some(ui) = w.upgrade() { ui.set_focus_sec(-1); }
        });
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_rename_section(move |s, name| {
        a.borrow_mut().board.rename_section(s as SectionId, name.as_str());
        refresh(&a, &w.unwrap());
    });
    // empty section: delete right away; otherwise the header asks first
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_delete_section(move |s| {
        let empty = a.borrow().board.section(s as SectionId).is_some_and(|x| x.is_empty());
        if empty { delete_section_animated(&a, &w, s as SectionId); } else { w.unwrap().set_confirm_sec(s); }
    });
    // notes: typing saves (debounced); the row reports its wanted height and the list reflows
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_note_edited(move |s, body| {
        a.borrow_mut().board.set_note(s as SectionId, body.as_str());
        persist(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_note_height(move |s, h| {
        let s = s as SectionId;
        let old = a.borrow().note_h.get(&s).copied();
        if old.is_some_and(|o| (o - h).abs() < 0.5) { return; }
        a.borrow_mut().note_h.insert(s, h);
        refresh(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_delete_section_confirmed(move |s| delete_section_animated(&a, &w, s as SectionId));

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_add_task(move |sec, text| {
        if a.borrow_mut().board.add_task(sec as SectionId, text.as_str()).is_some() { refresh(&a, &w.unwrap()); }
    });
    // inline task editor wraps: it reports the height it wants (0 = done editing)
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_task_height(move |t, h| {
        let want = (h > a.borrow().metrics.row + 0.5).then_some((t as TaskId, h));
        let cur = a.borrow().edit_h;
        let same = match (cur, want) {
            (None, None) => true,
            (Some((ct, ch)), Some((wt, wh))) => ct == wt && (ch - wh).abs() < 0.5,
            (Some((ct, _)), None) => ct != t as TaskId && h <= 0.0, // another row closing: keep
            _ => false,
        };
        if same { return; }
        a.borrow_mut().edit_h = want;
        refresh(&a, &w.unwrap());
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_rename_task(move |t, text| {
        a.borrow_mut().board.rename_task(t as TaskId, text.as_str());
        refresh(&a, &w.unwrap());
    });
    // delete: fade the row out (220 ms), then remove it so the rows below glide up
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_delete_task(move |t| {
        let t = t as TaskId;
        if let Some(slot) = a.borrow().slots.slot_of(RowKey::Task(t)) {
            let st = a.borrow();
            let mut r = st.model.row_data(slot).unwrap();
            r.shown = false;
            r.leaving = true;
            st.model.set_row_data(slot, r);
        }
        let (a, w) = (a.clone(), w.clone());
        Timer::single_shot(Duration::from_millis(220), move || {
            a.borrow_mut().board.delete_task(t);
            if let Some(ui) = w.upgrade() { refresh(&a, &ui); }
        });
    });
}

/// Fade out the section's header and rows (220 ms), then remove it so the rest glides up.
fn delete_section_animated(app: &Shared, w: &slint::Weak<AppWindow>, s: SectionId) {
    {
        let st = app.borrow();
        for slot in 0..st.slots.len() {
            let Some(k) = st.slots.key(slot) else { continue };
            let owner = match k {
                RowKey::Header(x) | RowKey::DoneLabel(x) | RowKey::AddRow(x) | RowKey::Note(x) => Some(x),
                RowKey::Task(t) => st.board.section_of(t),
                RowKey::NewSection => None,
            };
            if owner == Some(s) {
                let mut r = st.model.row_data(slot).unwrap();
                r.shown = false;
                r.leaving = true;
                st.model.set_row_data(slot, r);
            }
        }
    }
    let (a, w) = (app.clone(), w.clone());
    Timer::single_shot(Duration::from_millis(220), move || {
        a.borrow_mut().board.delete_section(s);
        if let Some(ui) = w.upgrade() { refresh(&a, &ui); }
    });
}

fn wire_task_drag(ui: &AppWindow, app: &Shared) {
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_grip_down(move |slot, off| {
        let ui = w.unwrap();
        let Some(RowKey::Task(t)) = key_of(&a, slot) else { return };
        let st = a.borrow();
        let r = st.model.row_data(slot as usize).unwrap();
        ui.set_ghost_text(r.text.clone());
        ui.set_ghost_kind(1);
        ui.set_ghost_h(r.h);
        ui.set_ghost_settling(false);
        ui.set_ghost_y(r.y);
        ui.set_ghost_visible(true);
        ui.set_dragging(slot);
        drop(st);
        a.borrow_mut().drag = Some(TaskDrag { task: t, offset: off, hover: None, timer: None });
    });

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_grip_move(move |_slot, py| {
        let ui = w.unwrap();
        let Some((task, offset)) = a.borrow().drag.as_ref().map(|d| (d.task, d.offset)) else { return };
        ui.set_ghost_y(py - offset);
        drag_autoscroll(&ui, py);

        // the section under the pointer, and whether the pointer is on its header
        let (target, over_header, idx, open, notes) = {
            let st = a.borrow();
            let mut target = st.board.sections[0].id;
            for s in &st.board.sections {
                if st.row_y(RowKey::Header(s.id)).is_some_and(|y| y <= py) { target = s.id; }
            }
            let sec = st.board.section(target).unwrap();
            let over = st.row_y(RowKey::Header(target)).is_some_and(|y| py < y + st.metrics.header);
            let idx = if over || !sec.open {
                usize::MAX
            } else {
                sec.tasks().iter().filter(|t| !t.done && t.id != task)
                    .filter(|t| st.row_y(RowKey::Task(t.id)).is_some_and(|y| y + st.metrics.row / 2.0 < py))
                    .count()
            };
            (target, over, idx, sec.open, !sec.is_todo())
        };
        // a notes section is never a drop target: no highlight, no auto-open, no move
        // (move_task rejects it too); on release the ghost returns to the task's own row
        let header_slot = a.borrow().slots.slot_of(RowKey::Header(target)).unwrap() as i32;
        ui.set_drop_header(if over_header && !notes { header_slot } else { -1 });
        if notes {
            if let Some(d) = a.borrow_mut().drag.as_mut() { d.hover = None; d.timer = None; }
            return;
        }

        // hovering a collapsed header for 400 ms opens it
        if over_header && !open {
            let mut st = a.borrow_mut();
            let d = st.drag.as_mut().unwrap();
            if d.hover != Some(target) {
                d.hover = Some(target);
                let timer = Timer::default();
                let (a2, w2) = (a.clone(), w.clone());
                timer.start(TimerMode::SingleShot, Duration::from_millis(400), move || {
                    a2.borrow_mut().board.set_open(target, true);
                    if let Some(ui) = w2.upgrade() { refresh(&a2, &ui); }
                });
                d.timer = Some(timer);
            }
        } else if let Some(d) = a.borrow_mut().drag.as_mut() {
            d.hover = None;
            d.timer = None;
        }

        let changed = a.borrow_mut().board.move_task(task, target, idx);
        if changed { refresh(&a, &ui); }
    });

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_grip_up(move |_slot| {
        let ui = w.unwrap();
        let Some(d) = a.borrow_mut().drag.take() else { return };
        ui.set_drop_header(-1);
        ui.set_ghost_settling(true);
        if let Some(y) = a.borrow().row_y(RowKey::Task(d.task)) { ui.set_ghost_y(y); }
        settle_ghost(w.clone());
    });
}

fn wire_section_drag(ui: &AppWindow, app: &Shared) {
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_sec_grip_down(move |slot, off| {
        let ui = w.unwrap();
        let Some(RowKey::Header(s)) = key_of(&a, slot) else { return };
        let st = a.borrow();
        let r = st.model.row_data(slot as usize).unwrap();
        ui.set_ghost_text(r.text.clone());
        ui.set_ghost_kind(0);
        ui.set_ghost_h(r.h);
        ui.set_ghost_settling(false);
        ui.set_ghost_y(r.y);
        ui.set_ghost_visible(true);
        ui.set_dragging(slot);
        ui.set_drag_sec(r.sec);
        drop(st);
        a.borrow_mut().sec_drag = Some((s, off));
    });

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_sec_grip_move(move |_slot, py| {
        let ui = w.unwrap();
        let Some((s, off)) = a.borrow().sec_drag else { return };
        ui.set_ghost_y(py - off);
        drag_autoscroll(&ui, py);
        let to = {
            let st = a.borrow();
            // new index = number of other sections whose header centre is above the pointer
            st.board.sections.iter().filter(|x| x.id != s)
                .filter(|x| st.row_y(RowKey::Header(x.id)).is_some_and(|y| y + st.metrics.header / 2.0 < py))
                .count()
        };
        let changed = a.borrow_mut().board.move_section(s, to);
        if changed {
            refresh(&a, &ui);
            ui.set_drag_sec(to as i32);
        }
    });

    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_sec_grip_up(move |_slot| {
        let ui = w.unwrap();
        let Some((s, _)) = a.borrow_mut().sec_drag.take() else { return };
        ui.set_ghost_settling(true);
        if let Some(y) = a.borrow().row_y(RowKey::Header(s)) { ui.set_ghost_y(y); }
        settle_ghost(w.clone());
    });
}

/// Pointer near the top/bottom edge of the visible list while dragging: scroll one step.
/// `py` is in list (content) coordinates.
fn drag_autoscroll(ui: &AppWindow, py: f32) {
    let step = layout::autoscroll(py + ui.get_list_scroll(), ui.get_list_h());
    if step != 0.0 { ui.invoke_scroll_by(step); }
}

/// After the ghost glides onto its slot, hide it and reveal the real row.
fn settle_ghost(w: Weak<AppWindow>) {
    Timer::single_shot(Duration::from_millis(230), move || {
        if let Some(ui) = w.upgrade() {
            ui.set_ghost_visible(false);
            ui.set_ghost_settling(false);
            ui.set_dragging(-1);
            ui.set_drag_sec(-1);
        }
    });
}

fn wire_window(ui: &AppWindow, app: &Shared) {
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_move_window(move |dx, dy| {
        let ui = w.unwrap();
        let win = ui.window();
        let s = win.scale_factor();
        let p = win.position();
        win.set_position(PhysicalPosition::new(p.x + (dx * s) as i32, p.y + (dy * s) as i32));
        persist(&a, &ui);
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_resize_window(move |dx, dy| {
        let ui = w.unwrap();
        let win = ui.window();
        let s = win.scale_factor();
        let sz = win.size();
        let nw = (sz.width as f32 + dx * s).max(280.0 * s);
        let nh = (sz.height as f32 + dy * s).max(170.0 * s);
        win.set_size(PhysicalSize::new(nw as u32, nh as u32));
        persist(&a, &ui);
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_hide_to_tray(move || {
        let ui = w.unwrap();
        let (ok, seen) = { let st = a.borrow(); (st.tray_ok, st.board.settings.tray_hint_seen) };
        match minus_action(ok, seen) {
            Minus::Quit => ui.invoke_quit(),
            Minus::Hint => ui.set_tray_hint(true),
            Minus::Hide => apply_show(&a, &ui, Show::ToTray),
        }
    });
    // "Mengerti" on the one-time note: remember it, then hide as asked
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_tray_hint_ok(move || {
        let ui = w.unwrap();
        ui.set_tray_hint(false);
        a.borrow_mut().board.settings.tray_hint_seen = true;
        apply_show(&a, &ui, Show::ToTray); // persists the board too
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_quit(move || {
        persist(&a, &w.unwrap());
        let st = a.borrow();
        st.saver.flush(&st.board);
        let _ = slint::quit_event_loop();
    });
}

/// Edge tab window size (logical px). Off: 14 px tab + room to widen to 17 px on hover.
/// With a timer: 20 px wide (23 on hover), tall enough for the stacked time and its bar.
fn tab_size(timer: bool) -> (f32, f32) {
    if timer { (24.0, 118.0) } else { (18.0, 84.0) }
}

/// Off-screen x just beyond `side` for a window `w` px wide.
fn offscreen_x(side: win::Side, area: win::Area, w: i32) -> i32 {
    match side { win::Side::Left => area.0 - w - 24, win::Side::Right => area.2 + 24 }
}

/// Switch the window into edge-tab form (small, no glass) and return (start x, end x, y) for the
/// tab, given where the widget was (`pos`).
fn enter_tab(ui: &AppWindow, side: win::Side, pos: PhysicalPosition, area: win::Area, timer: bool) -> (i32, i32, i32) {
    let s = ui.window().scale_factor();
    let (tw, th) = tab_size(timer);
    let (tw, th) = ((tw * s) as i32, (th * s) as i32);
    ui.set_tab_left(side == win::Side::Left);
    ui.set_tab_mode(true);
    win::set_glass(ui, false);
    ui.window().set_size(PhysicalSize::new(tw as u32, th as u32));
    let ty = win::tab_y(pos.y, th, area, s);
    match side {
        win::Side::Left => (area.0 - tw, area.0, ty),
        win::Side::Right => (area.2, area.2 - tw, ty),
    }
}

/// The timer appeared or went while the widget sits as the edge tab (time-up ended after 30 s):
/// resize the tab in place, still flush on its edge and centred where it was. No slide.
fn retab(app: &Shared, ui: &AppWindow, timer: bool) {
    let side = {
        let st = app.borrow();
        if st.moving { return; }
        match st.hidden { Some(h) => h.side, None => return }
    };
    let s = ui.window().scale_factor();
    let (tw, th) = tab_size(timer);
    let (w, h) = ((tw * s) as i32, (th * s) as i32);
    let (cur, sz) = (ui.window().position(), ui.window().size());
    if sz.width as i32 == w && sz.height as i32 == h { return; }
    let area = win::work_area(ui);
    let y = (cur.y + (sz.height as i32 - h) / 2).clamp(area.1, area.3 - h);
    let x = match side { win::Side::Left => area.0, win::Side::Right => area.2 - w };
    ui.window().set_size(PhysicalSize::new(w as u32, h as u32));
    ui.window().set_position(PhysicalPosition::new(x, y));
}

/// Launch with the widget saved as hidden: appear directly as the edge tab, no slide.
fn start_as_tab(app: &Shared, ui: &AppWindow, side: win::Side) {
    let (pos, size) = (ui.window().position(), ui.window().size());
    let area = win::work_area(ui);
    app.borrow_mut().hidden = Some(Hidden { side, pos, size });
    let (_, ex, ty) = enter_tab(ui, side, pos, area, false); // a timer never survives a restart
    ui.window().set_position(PhysicalPosition::new(ex, ty));
}

thread_local! { static SCROLL: RefCell<Option<Timer>> = RefCell::new(None); }

/// Smooth scroll of the list to its end (300 ms ease-out), after rows have been laid out.
fn smooth_scroll_to_end(ui: &AppWindow) {
    let start_y = ui.get_list_scroll();
    let target = (ui.get_list_h() - (ui.get_content_height() + 12.0)).min(0.0);
    if start_y <= target + 0.5 { return; }
    let t0 = std::time::Instant::now();
    let w = ui.as_weak();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(ui) = w.upgrade() else { return };
        let t = (t0.elapsed().as_secs_f32() / 0.3).min(1.0);
        let want = start_y + (target - start_y) * (1.0 - (1.0 - t).powi(3));
        ui.invoke_scroll_by(ui.get_list_scroll() - want);
        if t >= 1.0 { SCROLL.with(|s| if let Some(t) = s.borrow().as_ref() { t.stop() }); }
    });
    SCROLL.with(|s| *s.borrow_mut() = Some(timer));
}

fn wire_hide(ui: &AppWindow, app: &Shared) {
    // widget slides out (380 ms ease-in), then the edge tab slides in (250 ms ease-out)
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_hide_to_edge(move || {
        let ui = w.unwrap();
        if a.borrow().moving || a.borrow().hidden.is_some() { return; }
        let win_ = ui.window();
        let (pos, size) = (win_.position(), win_.size());
        let area = win::work_area(&ui);
        let side = win::nearest_side(pos.x, size.width as i32, area);
        {
            let mut st = a.borrow_mut();
            st.hidden = Some(Hidden { side, pos, size });
            st.moving = true;
        }
        let out = PhysicalPosition::new(offscreen_x(side, area, size.width as i32), pos.y);
        let (a2, w2) = (a.clone(), w.clone());
        win::animate_window(w.clone(), pos, out, 380, win::ease_in, Box::new(move || {
            let Some(ui) = w2.upgrade() else { return };
            let timer = a2.borrow().pomo.badge(std::time::Instant::now()).is_some();
            let (sx, ex, ty) = enter_tab(&ui, side, pos, area, timer);
            let (a3, w3) = (a2.clone(), w2.clone());
            win::animate_window(w2.clone(), PhysicalPosition::new(sx, ty), PhysicalPosition::new(ex, ty), 250, win::ease_out,
                Box::new(move || {
                    a3.borrow_mut().moving = false;
                    if let Some(ui) = w3.upgrade() {
                        // time-up may have ended mid-slide (retab skips while moving, and the
                        // tick has stopped since): size the tab for what shows now
                        let timer = a3.borrow().pomo.badge(std::time::Instant::now()).is_some();
                        retab(&a3, &ui, timer);
                        persist(&a3, &ui);
                    }
                }));
        }));
    });

    // tab slides out (160 ms), widget glides back to where it was (420 ms ease-out)
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_reveal(move || {
        let ui = w.unwrap();
        if a.borrow().moving { return; }
        let Some(mut h) = a.borrow_mut().hidden.take() else { return };
        a.borrow_mut().moving = true;
        let area = win::work_area(&ui);
        // the screen may have changed while hidden: come back fully on this monitor
        let ((x, y), (sw, sh)) = store::fit_into((h.pos.x, h.pos.y), (h.size.width as i32, h.size.height as i32), area);
        h.pos = PhysicalPosition::new(x, y);
        h.size = PhysicalSize::new(sw as u32, sh as u32);
        let cur = ui.window().position();
        let tw = ui.window().size().width as i32;
        let tab_out = PhysicalPosition::new(match h.side { win::Side::Left => area.0 - tw, win::Side::Right => area.2 }, cur.y);
        let (a2, w2) = (a.clone(), w.clone());
        win::animate_window(w.clone(), cur, tab_out, 160, win::ease_in, Box::new(move || {
            let Some(ui) = w2.upgrade() else { return };
            ui.set_tab_mode(false);
            win::set_glass(&ui, true);
            ui.window().set_size(h.size);
            let from = PhysicalPosition::new(offscreen_x(h.side, area, h.size.width as i32), h.pos.y);
            let (a3, w3) = (a2.clone(), w2.clone());
            win::animate_window(w2.clone(), from, h.pos, 420, win::ease_out,
                Box::new(move || {
                    a3.borrow_mut().moving = false;
                    if let Some(ui) = w3.upgrade() { persist(&a3, &ui); }
                }));
        }));
    });

    // drag the edge tab along the edge; the widget will reappear level with it
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_tab_drag(move |dy| {
        let ui = w.unwrap();
        let mut st = a.borrow_mut();
        if st.moving { return; }
        let Some(h) = st.hidden.as_mut() else { return };
        let (s, area) = (ui.window().scale_factor(), win::work_area(&ui));
        let (cur, th) = (ui.window().position(), ui.window().size().height as i32);
        let y = (cur.y + (dy * s) as i32).clamp(area.1, area.3 - th);
        ui.window().set_position(PhysicalPosition::new(cur.x, y));
        h.pos.y = win::widget_y_for_tab(y, th, h.size.height as i32, area, s);
    });
    let (a, w) = (app.clone(), ui.as_weak());
    ui.on_tab_dropped(move || { if let Some(ui) = w.upgrade() { persist(&a, &ui); } });
}
