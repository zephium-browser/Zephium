use super::*;
const BLOCKS: &[(&str, &str, &str)] = &[
    ("Title", "# ", "h1"),
    ("Heading", "## ", "h2"),
    ("Subheading", "### ", "h3"),
    ("Text", "", "paragraph body"),
    ("Checklist", "- [ ] ", "todo task checkbox check"),
    ("Bullets", "- ", "list ul bullet"),
    ("Numbered list", "1. ", "ol number ordered"),
    ("Quote", "> ", "blockquote citation"),
    ("Code block", "```", "snippet pre"),
    ("Divider", "---", "hr rule line separator"),
    ("Table", "| Name | Value |\n| --- | --- |\n|  |  |", "grid"),
];
pub(super) fn slash(s: &str, at: usize) -> Option<&str> {
    s.get(..at)?
        .strip_prefix('/')
        .filter(|q| q.len() < 32 && !q.contains('/'))
}
pub(super) fn matching(query: &str) -> Vec<(&'static str, &'static str)> {
    let q = query.to_ascii_lowercase();
    BLOCKS
        .iter()
        .filter(|(name, _, aliases)| name.to_ascii_lowercase().contains(&q) || aliases.contains(&q))
        .map(|&(n, m, _)| (n, m))
        .collect()
}
pub(super) fn shortcut(k: &gpui::Keystroke) -> Option<&'static str> {
    match (k.modifiers.alt, k.modifiers.shift, k.key.as_str()) {
        (true, false, "0") => Some(""),
        (true, false, "1") => Some("# "),
        (true, false, "2") => Some("## "),
        (true, false, "3") => Some("### "),
        (true, false, "c") => Some("```"),
        (false, true, "l") => Some("- [ ] "),
        (false, true, "u") => Some("- [x] "),
        (false, true, "8" | "*") => Some("- "),
        (false, true, "7" | "&") => Some("1. "),
        (false, true, "b") => Some("> "),
        _ => None,
    }
}
impl Shell {
    /// Turns the line one writes in into another kind of line.
    pub(super) fn apply_block(
        &mut self,
        mark: &str,
        slash: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.caret(cx);
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        let row = d.row;
        if mark == "- [x] " {
            let kind = words::lead(&d.writing.before).kind;
            if let words::Kind::Check(done) = kind {
                self.tick_line(row, !done, cx)
            }
            return;
        }
        if slash {
            d.writing.words.replace(0..at, Default::default());
        } else if d.anchor.is_some() && mark != "```" {
            return self.set_block(mark, w, cx);
        }
        d.anchor = None;
        d.caret = at;
        let at = if slash { 0 } else { at };
        let words = d.writing.words.clone();
        let before = d.writing.before.clone();
        let range = d.body.line_start_offset(row)..d.body.line_end_offset(row);
        let fence = d.fences.partition_point(|&i| i < row);
        let (range, new, next) = if d.in_code(row) {
            if !matches!(mark, "" | "```") {
                return;
            }
            let Some(&close) = d.fences.get(fence) else {
                return;
            };
            let open = d.fences[fence - 1];
            // What stood in the code stays as it reads.
            let inner: Vec<_> = (open + 1..close)
                .map(|row| words::line("", &words::Words::plain(d.line(row))))
                .collect();
            let range = d.body.line_start_offset(open)..d.body.line_end_offset(close);
            (range, inner.join("\n"), row - 1)
        } else if d.writing.cell.is_some() {
            return;
        } else if mark == "```" {
            (range, format!("```\n{}\n```", words.text()), row + 1)
        } else if mark == "---" {
            (
                range,
                format!("---\n{}", words::line(&before, &words)),
                row + 1,
            )
        } else if mark.starts_with('|') {
            let own = words::line(&before, &words);
            let first = if own.is_empty() {
                String::new()
            } else {
                format!("{own}\n")
            };
            let next = row + usize::from(!own.is_empty());
            if !d.change(range, &format!("{first}{mark}"), false) {
                return self.notice("This note is too long", cx);
            }
            self.write_in(next, 0, 0..usize::MAX, false, w, cx);
            return self.save_note(cx);
        } else if slash {
            d.writing.before = write::remark(&before, mark);
            d.store(false);
            d.renumber(row);
            self.paragraph(row, 0, w, cx);
            if let Some(d) = &mut self.places.books.doc {
                d.growing = mark.starts_with('#');
            }
            return self.save_note(cx);
        } else {
            return self.set_block(mark, w, cx);
        };
        if !d.change(range, &new, false) {
            return self.notice("This note is too long", cx);
        }
        self.paragraph(next, at, w, cx);
        self.save_note(cx);
    }
}
