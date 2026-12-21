//! Board -> Markdown text (pure; the save dialog lives in main.rs).

use crate::model::{Board, SectionKind};
use std::fmt::Write;

/// Markdown in display order: every section's heading, to-do tasks active first then done,
/// notes as written. `stamp` is the export time, e.g. "14-12-2026 15:30".
pub fn to_markdown(b: &Board, stamp: &str) -> String {
    let mut out = format!("# To-do List\n_Diekspor {stamp}_\n");
    for s in &b.sections {
        let _ = write!(out, "\n## {}\n", s.name);
        match &s.kind {
            SectionKind::Todo { tasks } => {
                let (act, done): (Vec<_>, Vec<_>) = tasks.iter().partition(|t| !t.done);
                for t in act.iter().chain(&done) {
                    let _ = writeln!(out, "- [{}] {}", if t.done { "x" } else { " " }, t.text);
                }
            }
            SectionKind::Notes { body } => {
                let body = body.trim_end();
                if !body.trim().is_empty() { let _ = writeln!(out, "{body}"); }
            }
        }
    }
    out
}

/// Suggested file name for the save dialog.
/// A name typed without an extension still gets `.md`.
pub fn with_md(p: std::path::PathBuf) -> std::path::PathBuf {
    if p.extension().is_some() { p } else { p.with_extension("md") }
}

pub fn file_name(y: u16, m: u16, d: u16) -> String {
    format!("todo-{y:04}{m:02}{d:02}.md")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Section, SectionKind, Settings, Task};

    fn board() -> Board {
        let t = |id, text: &str, done| Task { id, text: text.into(), done };
        Board {
            sections: vec![
                // stored order has the done task first: export follows the view (active first)
                Section { id: 1, name: "Kerjaan".into(), open: false,
                    kind: SectionKind::Todo { tasks: vec![t(2, "B", true), t(3, "A", false)] } },
                Section { id: 4, name: "Catatan rapat".into(), open: true,
                    kind: SectionKind::Notes { body: "baris 1\nbaris 2".into() } },
            ],
            next_id: 5,
            settings: Settings::default(),
        }
    }

    #[test]
    fn markdown_format() {
        assert_eq!(
            to_markdown(&board(), "14-12-2026 15:30"),
            "# To-do List\n_Diekspor 14-12-2026 15:30_\n\n## Kerjaan\n- [ ] A\n- [x] B\n\n## Catatan rapat\nbaris 1\nbaris 2\n"
        );
    }

    #[test]
    fn empty_sections_keep_their_heading() {
        let mut b = board();
        b.sections[0].kind = SectionKind::Todo { tasks: vec![] };
        b.sections[1].kind = SectionKind::Notes { body: "  \n".into() };
        assert_eq!(to_markdown(&b, "x"), "# To-do List\n_Diekspor x_\n\n## Kerjaan\n\n## Catatan rapat\n");
    }

    #[test]
    fn md_extension_is_added_when_missing() {
        use std::path::PathBuf;
        assert_eq!(with_md(PathBuf::from("C:/x/todo")), PathBuf::from("C:/x/todo.md"));
        assert_eq!(with_md(PathBuf::from("C:/x/todo.md")), PathBuf::from("C:/x/todo.md"));
        assert_eq!(with_md(PathBuf::from("C:/x/todo.txt")), PathBuf::from("C:/x/todo.txt"));
    }

    #[test]
    fn file_name_uses_date() {
        assert_eq!(file_name(2026, 12, 4), "todo-20261204.md");
    }
}
