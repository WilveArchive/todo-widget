//! Pure list layout: where every row sits (in list coordinates) for a given board.
//! Slint draws rows at these `y` values and animates the changes.

use crate::model::{Board, SectionId, SectionKind, TaskId};
use std::collections::HashMap;

const TOP: f32 = 6.0;
const SECTION_GAP: f32 = 2.0;
const SECTION_PAD: f32 = 4.0;
const NEW_SECTION_GAP: f32 = 6.0;
pub const NEW_SECTION_H: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub header: f32,
    pub row: f32,
    pub label: f32,
    pub add: f32,
}

impl Metrics {
    pub fn for_font(px: f32) -> Metrics {
        let row = (px * 2.3).round();
        Metrics { header: (px * 2.6).round(), row, label: 26.0, add: row }
    }
    /// Height a notes row takes before the UI has reported its real height.
    pub fn default_note(&self) -> f32 {
        self.row * 3.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Header(SectionId),
    Task(TaskId),
    DoneLabel(SectionId),
    AddRow(SectionId),
    Note(SectionId),
    NewSection,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub key: RowKey,
    pub y: f32,
    pub shown: bool,
}

const AUTOSCROLL_EDGE: f32 = 30.0;
const AUTOSCROLL_STEP: f32 = 8.0;

/// While dragging: how far to scroll the list for a pointer at `py_view` (relative to the
/// visible list, `view_h` tall). Negative = up. One step per pointer move.
pub fn autoscroll(py_view: f32, view_h: f32) -> f32 {
    if py_view < AUTOSCROLL_EDGE { -AUTOSCROLL_STEP }
    else if py_view > view_h - AUTOSCROLL_EDGE { AUTOSCROLL_STEP }
    else { 0.0 }
}

/// Height of a task row: one row, or taller while its text is being edited over several lines.
pub fn task_h(m: &Metrics, t: TaskId, edit: Option<(TaskId, f32)>) -> f32 {
    match edit { Some((e, h)) if e == t => h.max(m.row), _ => m.row }
}

/// Every row of the board with its target position, plus the total content height.
/// `edit`: the task whose inline editor wraps over several lines, with the height it wants.
pub fn layout(b: &Board, m: &Metrics, note_h: &HashMap<SectionId, f32>, edit: Option<(TaskId, f32)>) -> (Vec<Placement>, f32) {
    let mut out = Vec::new();
    let mut y = TOP;
    let mut put = |key, y, shown| out.push(Placement { key, y, shown });
    for s in &b.sections {
        let hy = y;
        put(RowKey::Header(s.id), hy, true);
        y += m.header;
        match &s.kind {
            SectionKind::Todo { tasks } => {
                let (act, done): (Vec<_>, Vec<_>) = tasks.iter().partition(|t| !t.done);
                if s.open {
                    for t in &act { put(RowKey::Task(t.id), y, true); y += task_h(m, t.id, edit); }
                    put(RowKey::AddRow(s.id), y, true);
                    y += m.add;
                    put(RowKey::DoneLabel(s.id), y, !done.is_empty());
                    if !done.is_empty() { y += m.label; }
                    for t in &done { put(RowKey::Task(t.id), y, true); y += task_h(m, t.id, edit); }
                    y += SECTION_PAD;
                } else {
                    for t in act.iter().chain(&done) { put(RowKey::Task(t.id), hy, false); }
                    put(RowKey::AddRow(s.id), hy, false);
                    put(RowKey::DoneLabel(s.id), hy, false);
                }
            }
            SectionKind::Notes { .. } => {
                if s.open {
                    put(RowKey::Note(s.id), y, true);
                    y += note_h.get(&s.id).copied().unwrap_or(m.default_note()) + SECTION_PAD;
                } else {
                    put(RowKey::Note(s.id), hy, false);
                }
            }
        }
        y += SECTION_GAP;
    }
    let ny = y + NEW_SECTION_GAP;
    put(RowKey::NewSection, ny, true);
    (out, ny + NEW_SECTION_H)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Board;

    fn find(p: &[Placement], k: RowKey) -> &Placement {
        p.iter().find(|x| x.key == k).unwrap()
    }
    fn ids(b: &Board, sec: &str) -> (u64, Vec<u64>) {
        let s = b.sections.iter().find(|s| s.name == sec).unwrap();
        (s.id, s.tasks().iter().map(|t| t.id).collect())
    }

    #[test]
    fn font_metrics_xl() {
        let m = Metrics::for_font(17.0);
        assert_eq!((m.header, m.row), (44.0, 39.0));
    }

    #[test]
    fn layout_positions_m() {
        let m = Metrics::for_font(13.0);
        assert_eq!((m.header, m.row), (34.0, 30.0));
        let b = Board::sample();
        let (k, tasks) = ids(&b, "Kerjaan");
        let (p, _) = layout(&b, &m, &Default::default(), None);
        assert_eq!(find(&p, RowKey::Header(k)).y, 6.0);
        assert_eq!(find(&p, RowKey::Task(tasks[0])).y, 40.0);
    }

    #[test]
    fn toggle_done_moves_to_done_group() {
        let mut b = Board::sample();
        let (k, tasks) = ids(&b, "Kerjaan");
        b.toggle_done(tasks[0]);
        let (p, _) = layout(&b, &Metrics::for_font(13.0), &Default::default(), None);
        let label = find(&p, RowKey::DoneLabel(k));
        let t = find(&p, RowKey::Task(tasks[0]));
        assert!(label.shown && t.shown);
        assert!(t.y > label.y);
    }

    #[test]
    fn layout_collapsed_hides_children() {
        let b = Board::sample();
        let (s, tasks) = ids(&b, "Belanja");
        let (p, _) = layout(&b, &Metrics::for_font(13.0), &Default::default(), None);
        let hy = find(&p, RowKey::Header(s)).y;
        for t in tasks {
            let r = find(&p, RowKey::Task(t));
            assert!(!r.shown);
            assert_eq!(r.y, hy);
        }
        assert!(!find(&p, RowKey::AddRow(s)).shown);
    }

    fn with_notes() -> (Board, u64, u64) {
        let mut b = Board::sample();
        let n = b.add_section(crate::model::NewKind::Notes, "Catatan rapat");
        let after = b.add_section(crate::model::NewKind::Todo, "Sesudah");
        (b, n, after)
    }

    #[test]
    fn layout_uses_note_height() {
        let (b, n, after) = with_notes();
        let m = Metrics::for_font(13.0);
        let (p0, h0) = layout(&b, &m, &Default::default(), None);
        let tall: HashMap<_, _> = [(n, 120.0)].into();
        let (p1, h1) = layout(&b, &m, &tall, None);
        let shift = 120.0 - m.default_note();
        assert_eq!(find(&p1, RowKey::Header(after)).y - find(&p0, RowKey::Header(after)).y, shift);
        assert_eq!(h1 - h0, shift);
        assert_eq!(find(&p1, RowKey::Note(n)).y, find(&p1, RowKey::Header(n)).y + m.header);
    }

    #[test]
    fn edited_task_grows_and_pushes_rows_below() {
        let b = Board::sample();
        let m = Metrics::for_font(13.0);
        let (k, tasks) = ids(&b, "Kerjaan");
        let (p0, h0) = layout(&b, &m, &Default::default(), None);
        let (p1, h1) = layout(&b, &m, &Default::default(), Some((tasks[0], 70.0)));
        let shift = 70.0 - m.row;
        assert_eq!(find(&p1, RowKey::Task(tasks[0])).y, find(&p0, RowKey::Task(tasks[0])).y);
        assert_eq!(find(&p1, RowKey::Task(tasks[1])).y - find(&p0, RowKey::Task(tasks[1])).y, shift);
        assert_eq!(find(&p1, RowKey::AddRow(k)).y - find(&p0, RowKey::AddRow(k)).y, shift);
        assert_eq!(h1 - h0, shift);
        // a reported height below one row never shrinks it
        let (p2, _) = layout(&b, &m, &Default::default(), Some((tasks[0], 10.0)));
        assert_eq!(find(&p2, RowKey::Task(tasks[1])).y, find(&p0, RowKey::Task(tasks[1])).y);
    }

    #[test]
    fn notes_section_has_no_add_row() {
        let (b, n, _) = with_notes();
        let (p, _) = layout(&b, &Metrics::for_font(13.0), &Default::default(), None);
        assert!(!p.iter().any(|x| matches!(x.key, RowKey::AddRow(s) | RowKey::DoneLabel(s) if s == n)));
        assert!(find(&p, RowKey::Note(n)).shown);
    }

    #[test]
    fn autoscroll_near_edges_only() {
        // pointer y relative to the visible list, list 300 px tall
        assert_eq!(autoscroll(10.0, 300.0), -8.0);   // near the top: scroll up
        assert_eq!(autoscroll(-20.0, 300.0), -8.0);  // above the list too
        assert_eq!(autoscroll(285.0, 300.0), 8.0);   // near the bottom: scroll down
        assert_eq!(autoscroll(150.0, 300.0), 0.0);
        assert_eq!(autoscroll(30.0, 300.0), 0.0);    // exactly 30 px away: no scroll
        assert_eq!(autoscroll(270.0, 300.0), 0.0);
    }

    #[test]
    fn new_section_row_is_last() {
        let b = Board::sample();
        let (p, h) = layout(&b, &Metrics::for_font(13.0), &Default::default(), None);
        let ns = find(&p, RowKey::NewSection);
        assert!(p.iter().filter(|x| x.shown).all(|x| x.y <= ns.y));
        assert!(h > ns.y);
    }
}
