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
pub(super) fn number(line: &str) -> Option<&str> {
    let (n, _) = line.split_once(". ")?;
    (!n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
        .then(|| &line[..n.len() + 2])
}
pub(super) fn marker(text: &str) -> &str {
    ["- [x] ", "- [ ] ", "### ", "## ", "# ", "- ", "* ", "> "]
        .into_iter()
        .find(|p| text.starts_with(p))
        .or_else(|| number(text))
        .unwrap_or("")
}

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
    pub(super) fn apply_block(
        &mut self,
        mark: &str,
        slash: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        let Some((field, _)) = &d.input else { return };
        let field = field.read(cx);
        let raw = field.value();
        let text = if slash {
            raw.get(field.cursor()..).unwrap_or_default()
        } else {
            raw.as_ref()
        };
        let old = marker(text);
        if mark == "- [x] " && !matches!(old, "- [ ] " | "- [x] ") {
            return;
        }
        let body = &text[old.len()..];
        let prefix = match mark {
            "- [x] " if old == mark => "- [ ] ",
            "- [ ] " if old == "- [x] " => "",
            "1. " if number(old).is_some() => "",
            m if m == old => "",
            _ => mark,
        };
        let row = d.row;
        let mut range = d.body.line_start_offset(row)..d.body.line_end_offset(row);
        let fence = d.fences.partition_point(|&i| i < row);
        let (replacement, next, at) = match prefix {
            "" | "```" if d.in_code(row) && fence < d.fences.len() && row < d.fences[fence] => {
                let (open, close) = (d.fences[fence - 1], d.fences[fence]);
                range = d.body.line_start_offset(open)..d.body.line_end_offset(close);
                let inner = d
                    .body
                    .slice(d.body.line_start_offset(open + 1)..d.body.line_end_offset(close - 1));
                (inner.to_string(), row - 1, field.cursor())
            }
            "```" => (format!("```\n{text}\n```"), row + 1, text.len()),
            "---" => (format!("---\n{text}"), row + 1, 0),
            m if m.starts_with('|') => (format!("{m}{text}"), row + 2, 2),
            _ => (
                format!("{prefix}{body}"),
                row,
                prefix.len()
                    + if slash {
                        0
                    } else {
                        field.cursor().saturating_sub(old.len())
                    },
            ),
        };
        if !d.change(range, &replacement, false) {
            return self.notice("This note is too long", cx);
        }
        self.paragraph(next, at, w, cx);
        self.save_note(cx);
    }
    pub(super) fn redo_paragraph(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.prevent_default();
        cx.stop_propagation();
        let Some(d) = &mut self.places.books.doc else {
            return;
        };
        if let Some((after, row)) = d.redo.pop() {
            d.undo.push((std::mem::replace(&mut d.body, after), d.row));
            d.restore_fences();
            d.row = row;
            d.list.reset(d.body.lines_len());
            d.images.clear();
            d.prose.clear();
            d.dirty = true;
            self.paragraph(row, usize::MAX, w, cx);
            self.save_note(cx);
        }
    }
}
