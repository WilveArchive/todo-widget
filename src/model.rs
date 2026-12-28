//! Pure data model: sections of tasks or notes, and the operations on them.

use serde::{Deserialize, Serialize};

pub type SectionId = u64;
pub type TaskId = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SectionKind {
    Todo { tasks: Vec<Task> },
    Notes { body: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    pub name: String,
    pub open: bool,
    pub kind: SectionKind,
}

impl Section {
    /// Tasks in stored order (empty for a notes section).
    pub fn tasks(&self) -> &[Task] {
        match &self.kind {
            SectionKind::Todo { tasks } => tasks,
            SectionKind::Notes { .. } => &[],
        }
    }
    fn tasks_mut(&mut self) -> Option<&mut Vec<Task>> {
        match &mut self.kind {
            SectionKind::Todo { tasks } => Some(tasks),
            SectionKind::Notes { .. } => None,
        }
    }
    pub fn is_todo(&self) -> bool {
        matches!(self.kind, SectionKind::Todo { .. })
    }
    /// No tasks (to-do) or blank body (notes): such a section is deleted without confirming.
    pub fn is_empty(&self) -> bool {
        match &self.kind {
            SectionKind::Todo { tasks } => tasks.is_empty(),
            SectionKind::Notes { body } => body.trim().is_empty(),
        }
    }
}

/// A task is one line: line breaks, tabs and runs of spaces become single spaces, ends trimmed.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Kind chosen in the "+ Section baru" row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewKind { Todo, Notes }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style { #[default] Frosted, Matte, Classic }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontSize { S, #[default] M, L, XL }

impl FontSize {
    pub const ALL: [FontSize; 4] = [FontSize::S, FontSize::M, FontSize::L, FontSize::XL];
    pub fn px(self) -> f32 {
        match self { FontSize::S => 12.0, FontSize::M => 13.0, FontSize::L => 15.0, FontSize::XL => 17.0 }
    }
}

/// Accent palette (strong, "pop" colours chosen by the user).
pub const ACCENTS: [u32; 8] = [0xFFD60A, 0xFF2D55, 0xFF6B00, 0x00E676, 0x00B8FF, 0x7C4DFF, 0xFF00D4, 0xC6FF00];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side { Left, Right }

/// Window geometry in physical pixels; `hidden` = collapsed to that edge's tab.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub hidden: Option<Side>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub style: Style,
    pub accent: u32,
    pub font: FontSize,
    pub window: Option<WindowState>,
    /// The one-time "it goes to the hidden icons (^)" note on the first "–" has been read.
    pub tray_hint_seen: bool,
    /// Pomodoro durations last used, in seconds (clamped on load, see `pomo::limits`).
    pub focus_secs: u32,
    pub break_secs: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { style: Style::Frosted, accent: ACCENTS[0], font: FontSize::M, window: None, tray_hint_seen: false,
            focus_secs: 2400, break_secs: 600 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub sections: Vec<Section>,
    pub next_id: u64,
    #[serde(default)]
    pub settings: Settings,
}

impl Board {
    pub fn sample() -> Board {
        let mut b = Board { sections: vec![], next_id: 1, settings: Settings::default() };
        let seed: [(&str, bool, &[(&str, bool)]); 3] = [
            ("Kerjaan", true, &[("Kirim laporan mingguan", false), ("Review desain widget", false), ("Siapkan slide meeting", false), ("Balas email klien", true)]),
            ("Pribadi", true, &[("Bayar listrik", false), ("Olahraga sore", false), ("Telepon ibu", false)]),
            ("Belanja", false, &[("Kopi", true), ("Sabun", false)]),
        ];
        for (name, open, items) in seed {
            let id = b.fresh_id();
            let tasks = items.iter().map(|(text, done)| Task { id: b.fresh_id(), text: (*text).into(), done: *done }).collect();
            b.sections.push(Section { id, name: name.into(), open, kind: SectionKind::Todo { tasks } });
        }
        b
    }

    pub fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn section(&self, s: SectionId) -> Option<&Section> {
        self.sections.iter().find(|x| x.id == s)
    }
    fn section_mut(&mut self, s: SectionId) -> Option<&mut Section> {
        self.sections.iter_mut().find(|x| x.id == s)
    }
    /// Section that holds task `t`.
    pub fn section_of(&self, t: TaskId) -> Option<SectionId> {
        self.sections.iter().find(|s| s.tasks().iter().any(|x| x.id == t)).map(|s| s.id)
    }
    fn task_mut(&mut self, t: TaskId) -> Option<&mut Task> {
        self.sections.iter_mut().filter_map(|s| s.tasks_mut()).flatten().find(|x| x.id == t)
    }

    /// Flip done; returns the new state (false if the task does not exist).
    pub fn toggle_done(&mut self, t: TaskId) -> bool {
        match self.task_mut(t) {
            Some(x) => { x.done = !x.done; x.done }
            None => false,
        }
    }

    /// Put task `t` into section `to` at position `idx_active` among its active tasks.
    /// Returns false if nothing changed or `to` is a notes section.
    pub fn move_task(&mut self, t: TaskId, to: SectionId, idx_active: usize) -> bool {
        let Some(from) = self.section_of(t) else { return false };
        if !self.section(to).is_some_and(|s| s.is_todo()) { return false; }
        let others: Vec<TaskId> = self.section(to).unwrap().tasks().iter().filter(|x| !x.done && x.id != t).map(|x| x.id).collect();
        let idx = idx_active.min(others.len());
        if from == to {
            let cur: Vec<TaskId> = self.section(to).unwrap().tasks().iter().filter(|x| !x.done).map(|x| x.id).collect();
            if cur.iter().position(|&x| x == t) == Some(idx) { return false; }
        }
        let src = self.section_mut(from).unwrap().tasks_mut().unwrap();
        let pos = src.iter().position(|x| x.id == t).unwrap();
        let task = src.remove(pos);
        let dst = self.section_mut(to).unwrap().tasks_mut().unwrap();
        // insert before the idx-th remaining active task, or after the last active one
        let at = match others.get(idx) {
            Some(&before) => dst.iter().position(|x| x.id == before).unwrap(),
            None => dst.iter().rposition(|x| !x.done).map_or(0, |p| p + 1),
        };
        dst.insert(at, task);
        true
    }

    pub fn move_section(&mut self, s: SectionId, to_index: usize) -> bool {
        let Some(from) = self.sections.iter().position(|x| x.id == s) else { return false };
        let to = to_index.min(self.sections.len() - 1);
        if from == to { return false; }
        let sec = self.sections.remove(from);
        self.sections.insert(to, sec);
        true
    }

    /// Append a task after the last active one. Trimmed; empty text or a notes section -> None.
    pub fn add_task(&mut self, s: SectionId, text: &str) -> Option<TaskId> {
        let flat = one_line(text);
        let text = flat.as_str();
        if text.is_empty() || !self.section(s)?.is_todo() { return None; }
        let id = self.fresh_id();
        let tasks = self.section_mut(s)?.tasks_mut()?;
        let at = tasks.iter().rposition(|x| !x.done).map_or(0, |p| p + 1);
        tasks.insert(at, Task { id, text: text.into(), done: false });
        Some(id)
    }

    /// Rename; empty text keeps the old name and returns false.
    pub fn rename_task(&mut self, t: TaskId, text: &str) -> bool {
        let flat = one_line(text);
        let text = flat.as_str();
        if text.is_empty() { return false; }
        match self.task_mut(t) {
            Some(x) => { x.text = text.into(); true }
            None => false,
        }
    }

    pub fn delete_task(&mut self, t: TaskId) {
        for s in &mut self.sections {
            if let Some(tasks) = s.tasks_mut() { tasks.retain(|x| x.id != t); }
        }
    }

    /// Append an open section. A blank name becomes "Section baru" (to-do) or "Catatan" (notes).
    pub fn add_section(&mut self, kind: NewKind, name: &str) -> SectionId {
        let id = self.fresh_id();
        let name = match (name.trim(), kind) {
            ("", NewKind::Todo) => "Section baru",
            ("", NewKind::Notes) => "Catatan",
            (n, _) => n,
        };
        let kind = match kind {
            NewKind::Todo => SectionKind::Todo { tasks: vec![] },
            NewKind::Notes => SectionKind::Notes { body: String::new() },
        };
        self.sections.push(Section { id, name: name.into(), open: true, kind });
        id
    }

    /// Rename; empty text keeps the old name and returns false.
    pub fn rename_section(&mut self, s: SectionId, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() { return false; }
        match self.section_mut(s) {
            Some(x) => { x.name = name.into(); true }
            None => false,
        }
    }

    /// Remove a section together with its tasks or note.
    pub fn delete_section(&mut self, s: SectionId) {
        self.sections.retain(|x| x.id != s);
    }

    /// Replace a notes section's text; false for a to-do section or unknown id.
    pub fn set_note(&mut self, s: SectionId, body: &str) -> bool {
        match self.section_mut(s).map(|x| &mut x.kind) {
            Some(SectionKind::Notes { body: b }) => { *b = body.into(); true }
            _ => false,
        }
    }

    pub fn set_open(&mut self, s: SectionId, open: bool) {
        if let Some(x) = self.section_mut(s) { x.open = open; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sec_id(b: &Board, name: &str) -> SectionId {
        b.sections.iter().find(|s| s.name == name).unwrap().id
    }
    fn task_id(b: &Board, text: &str) -> TaskId {
        b.sections.iter().flat_map(|s| s.tasks()).find(|t| t.text == text).unwrap().id
    }
    fn active(b: &Board, name: &str) -> Vec<String> {
        let s = b.sections.iter().find(|s| s.name == name).unwrap();
        s.tasks().iter().filter(|t| !t.done).map(|t| t.text.clone()).collect()
    }

    #[test]
    fn rename_task_turns_line_breaks_into_spaces() {
        let mut b = Board::sample();
        let k = sec_id(&b, "Kerjaan");
        let id = b.add_task(k, "Lama").unwrap();
        assert!(b.rename_task(id, "Rapat\r\nbiro\nSenin\n"));
        assert_eq!(active(&b, "Kerjaan").last().unwrap(), "Rapat biro Senin");
    }

    #[test]
    fn add_task_squeezes_runs_of_spaces() {
        let mut b = Board::sample();
        let k = sec_id(&b, "Kerjaan");
        b.add_task(k, " Beli  tinta   printer ").unwrap();
        assert_eq!(active(&b, "Kerjaan").last().unwrap(), "Beli tinta printer");
    }

    #[test]
    fn rename_task_squeezes_runs_of_spaces() {
        // typing at a wrap point leaves the line's trailing space next to the typed one
        let mut b = Board::sample();
        let k = sec_id(&b, "Kerjaan");
        let id = b.add_task(k, "Lama").unwrap();
        assert!(b.rename_task(id, "revisi laporan  dan   bahan\t presentasi"));
        assert_eq!(active(&b, "Kerjaan").last().unwrap(), "revisi laporan dan bahan presentasi");
    }

    #[test]
    fn add_task_trims_and_rejects_empty() {
        let mut b = Board::sample();
        let k = sec_id(&b, "Kerjaan");
        let id = b.add_task(k, "  Beli tinta  ").unwrap();
        assert_eq!(active(&b, "Kerjaan").last().unwrap(), "Beli tinta");
        // new task sits before the done ones
        let tasks = b.section(k).unwrap().tasks();
        assert_eq!(tasks.iter().position(|t| t.id == id), Some(3));
        assert_eq!(b.add_task(k, "   "), None);
        b.sections.push(Section { id: 999, name: "N".into(), open: true, kind: SectionKind::Notes { body: String::new() } });
        assert_eq!(b.add_task(999, "x"), None);
    }

    #[test]
    fn rename_empty_keeps_old() {
        let mut b = Board::sample();
        let t = task_id(&b, "Bayar listrik");
        assert!(!b.rename_task(t, "  "));
        assert!(b.rename_task(t, " Bayar air "));
        assert_eq!(active(&b, "Pribadi")[0], "Bayar air");
    }

    #[test]
    fn delete_task_removes_it() {
        let mut b = Board::sample();
        let t = task_id(&b, "Olahraga sore");
        b.delete_task(t);
        assert_eq!(active(&b, "Pribadi"), ["Bayar listrik", "Telepon ibu"]);
        assert_eq!(b.section_of(t), None);
    }

    #[test]
    fn settings_default() {
        let st = Settings::default();
        assert_eq!(st.style, Style::Frosted);
        assert_eq!(st.accent, 0xFFD60A);
        assert_eq!(st.font, FontSize::M);
        assert_eq!([FontSize::S, FontSize::M, FontSize::L, FontSize::XL].map(|f| f.px()), [12.0, 13.0, 15.0, 17.0]);
    }

    #[test]
    fn board_without_settings_still_loads() {
        let json = r#"{"sections":[],"next_id":1}"#;
        let b: Board = serde_json::from_str(json).unwrap();
        assert_eq!(b.settings, Settings::default());
    }

    #[test]
    fn board_saved_before_the_tray_hint_has_not_seen_it() {
        let json = r#"{"sections":[],"next_id":1,"settings":{"style":"Matte","accent":16766474,"font":"L","window":null}}"#;
        let b: Board = serde_json::from_str(json).unwrap();
        assert!(!b.settings.tray_hint_seen);
        assert_eq!(b.settings.style, Style::Matte);
    }

    #[test]
    fn toggle_done_returns_new_state() {
        let mut b = Board::sample();
        let t = task_id(&b, "Kirim laporan mingguan");
        assert!(b.toggle_done(t));
        assert!(!active(&b, "Kerjaan").contains(&"Kirim laporan mingguan".to_string()));
        assert!(!b.toggle_done(t));
    }

    #[test]
    fn move_task_across_sections() {
        let mut b = Board::sample();
        let t = task_id(&b, "Kirim laporan mingguan");
        let p = sec_id(&b, "Pribadi");
        assert!(b.move_task(t, p, 1));
        assert_eq!(active(&b, "Pribadi"), ["Bayar listrik", "Kirim laporan mingguan", "Olahraga sore", "Telepon ibu"]);
        assert_eq!(active(&b, "Kerjaan"), ["Review desain widget", "Siapkan slide meeting"]);
    }

    #[test]
    fn move_task_same_place_is_noop() {
        let mut b = Board::sample();
        let t = task_id(&b, "Review desain widget");
        let k = sec_id(&b, "Kerjaan");
        assert!(!b.move_task(t, k, 1));
    }

    #[test]
    fn move_task_into_notes_rejected() {
        let mut b = Board::sample();
        b.sections.push(Section { id: 999, name: "Catatan".into(), open: true, kind: SectionKind::Notes { body: String::new() } });
        let before = serde_json::to_string(&b).unwrap();
        let t = task_id(&b, "Bayar listrik");
        assert!(!b.move_task(t, 999, 0));
        assert_eq!(serde_json::to_string(&b).unwrap(), before);
    }

    #[test]
    fn add_section_appends_open() {
        let mut b = Board::sample();
        let s = b.add_section(NewKind::Todo, "  Proyek  ");
        let last = b.sections.last().unwrap();
        assert_eq!((last.id, last.name.as_str(), last.open, last.is_todo()), (s, "Proyek", true, true));
        assert!(last.is_empty());
        // empty name falls back to a default; notes kind starts with an empty body
        let n = b.add_section(NewKind::Notes, "  ");
        let last = b.sections.last().unwrap();
        assert_eq!((last.id, last.name.as_str(), last.is_todo()), (n, "Catatan", false));
        assert!(last.is_empty());
        let d = b.add_section(NewKind::Todo, "");
        assert_eq!(b.section(d).unwrap().name, "Section baru");
    }

    #[test]
    fn rename_section_empty_keeps_old() {
        let mut b = Board::sample();
        let s = sec_id(&b, "Belanja");
        assert!(!b.rename_section(s, "   "));
        assert_eq!(b.section(s).unwrap().name, "Belanja");
        assert!(b.rename_section(s, " Pasar "));
        assert_eq!(b.section(s).unwrap().name, "Pasar");
        assert!(!b.rename_section(999, "x"));
    }

    #[test]
    fn delete_section_removes_tasks() {
        let mut b = Board::sample();
        let s = sec_id(&b, "Pribadi");
        let t = task_id(&b, "Bayar listrik");
        assert!(!b.section(s).unwrap().is_empty());
        b.delete_section(s);
        assert!(b.section(s).is_none());
        assert_eq!(b.section_of(t), None);
        assert_eq!(b.sections.len(), 2);
    }

    #[test]
    fn set_note_stores_body() {
        let mut b = Board::sample();
        let n = b.add_section(NewKind::Notes, "Rapat");
        assert!(b.set_note(n, "baris 1\nbaris 2"));
        assert_eq!(b.section(n).unwrap().kind, SectionKind::Notes { body: "baris 1\nbaris 2".into() });
        assert!(!b.section(n).unwrap().is_empty());
        // a to-do section has no note
        let k = sec_id(&b, "Kerjaan");
        assert!(!b.set_note(k, "x"));
        assert_eq!(b.section(k).unwrap().tasks().len(), 4);
    }

    #[test]
    fn move_section_reorders() {
        let mut b = Board::sample();
        let s = sec_id(&b, "Belanja");
        assert!(b.move_section(s, 0));
        let names: Vec<_> = b.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Belanja", "Kerjaan", "Pribadi"]);
        assert!(!b.move_section(s, 0));
    }
}
