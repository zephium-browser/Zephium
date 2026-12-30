//! Writing in a note. The field holds only words; what they are (a heading,
//! bold, a link) stands beside them and goes into the file as Markdown.
use super::*;
use words::{Face, Form, Kind, Link, Words};
use zephium_ui::parts::inline;

/// A place in the words of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    pub row: usize,
    pub at: usize,
}

/// The note as it was, and where one wrote in it.
pub(super) struct Step {
    pub body: Rope,
    pub row: usize,
    pub cell: usize,
    pub at: usize,
}

/// The line one writes in.
#[derive(Default)]
pub(super) struct Line {
    /// What the file holds around the words: the kind of line, or the cells
    /// beside this one.
    pub before: String,
    pub after: String,
    pub words: Words,
    /// Which cell, in a table.
    pub cell: Option<usize>,
    /// The form the next words get at this place, where it isn't the form of
    /// the word before.
    pub next: Option<(usize, Form)>,
}

/// What a key or a menu asks of the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Go {
    Up,
    Down,
    Left,
    Right,
    MoreUp,
    MoreDown,
    MoreLeft,
    MoreRight,
    Top,
    Bottom,
    MoreTop,
    MoreBottom,
    /// Another step of the caret, that ends a selection over several lines.
    Else,
    All,
    Back,
    Forward,
    In,
    Out,
}

/// What changed between two states of a field, where the caret now stands
/// behind what was written.
fn difference<'a>(old: &str, new: &'a str, caret: usize) -> (std::ops::Range<usize>, &'a str) {
    let caret = new.floor_char_boundary(caret);
    let tail = &new[caret..];
    let end = if old.ends_with(tail) {
        tail.len()
    } else {
        let same = old.bytes().rev().zip(new.bytes().rev());
        let mut n = same.take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(old.len() - n) || !new.is_char_boundary(new.len() - n) {
            n -= 1;
        }
        n
    };
    let (old_end, new_end) = (old.len() - end, new.len() - end);
    let same = old.bytes().zip(new.bytes()).take(old_end.min(new_end));
    let mut start = same.take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    (start..old_end, &new[start..new_end])
}

fn indent(mark: &str) -> &str {
    &mark[..mark.len() - mark.trim_start_matches([' ', '\t']).len()]
}

fn listed(kind: Kind) -> bool {
    matches!(kind, Kind::Bullet | Kind::Number(_) | Kind::Check(_))
}

impl Document {
    pub(super) fn line(&self, row: usize) -> String {
        self.body.slice_line(row).to_string()
    }

    pub(super) fn lines(&self, first: usize, last: usize) -> std::ops::Range<usize> {
        self.body.line_start_offset(first)..self.body.line_end_offset(last)
    }

    pub(super) fn fence(&self, row: usize) -> bool {
        self.fences.binary_search(&row).is_ok()
    }

    /// The line's words go into the note.
    pub(super) fn store(&mut self, typing: bool) -> bool {
        let w = &self.writing;
        let line = if self.in_code(self.row) {
            w.words.text().to_owned()
        } else if w.cell.is_some() {
            let words = w.words.write().replace('|', "\\|");
            format!("{}{words}{}", w.before, w.after)
        } else {
            words::line(&w.before, &w.words)
        };
        self.change(self.lines(self.row, self.row), &line, typing)
    }

    /// The numbers of a list go on from the line that changed.
    pub(super) fn renumber(&mut self, row: usize) {
        if row >= self.body.lines_len() {
            return;
        }
        let first = self.line(row);
        let first = words::lead(&first);
        let Kind::Number(mut count) = first.kind else {
            return;
        };
        for row in row + 1..self.body.lines_len().min(row + 1000) {
            let line = self.line(row);
            let lead = words::lead(&line);
            if listed(lead.kind) && lead.deep > first.deep {
                continue;
            }
            let Kind::Number(n) = lead.kind else { return };
            if lead.deep < first.deep {
                return;
            }
            count += 1;
            if n != count {
                self.number(row, lead.mark, count);
            }
        }
    }

    pub(super) fn number(&mut self, row: usize, mark: &str, count: u32) {
        let at = self.body.line_start_offset(row) + indent(mark).len();
        // A number may be written with zeros before it.
        let long = mark.trim_start().len() - 2;
        self.put(at..at + long, &count.to_string());
    }

    /// A line leaves its list, and the next one takes its number.
    pub(super) fn hand_number(&mut self, row: usize, was: &str) {
        let was = words::lead(was);
        let Kind::Number(count) = was.kind else {
            return;
        };
        if row + 1 >= self.body.lines_len() {
            return;
        }
        let next = self.line(row + 1);
        let next = words::lead(&next);
        if matches!(next.kind, Kind::Number(_)) && next.deep == was.deep {
            self.number(row + 1, next.mark, count);
            self.renumber(row + 1);
        }
    }
}

/// Writing in the open note, wherever it is open.
pub(crate) trait Writes: Desk {
    fn doc(&self) -> Option<&Document> {
        self.note().doc.as_ref()
    }
    fn doc_mut(&mut self) -> Option<&mut Document> {
        self.note_mut().doc.as_mut()
    }
    fn field(&self) -> Option<Entity<TextareaState>> {
        Some(self.doc()?.input.as_ref()?.0.clone())
    }

    /// Marks read as words; a known page by its name.
    fn read_words(&self, source: &str) -> Words {
        Words::read(source, |url| self.page_name(url).map(|n| n.to_string()))
    }

    /// A line as it is written in.
    fn take_line(&self, row: usize, cell: usize) -> Line {
        let Some(d) = self.doc() else {
            return Line::default();
        };
        let source = d.line(row);
        if d.in_code(row) {
            return Line {
                words: Words::plain(source),
                ..Default::default()
            };
        }
        if let Some(cells) = words::cells(&source)
            && !cells.is_empty()
        {
            let cell = cell.min(cells.len() - 1);
            let place = cells[cell].clone();
            return Line {
                before: source[..place.start].to_owned(),
                after: source[place.end..].to_owned(),
                words: self.read_words(&source[place]),
                cell: Some(cell),
                next: None,
            };
        }
        let mark = words::lead(&source).mark.to_owned();
        Line {
            words: self.read_words(&source[mark.len()..]),
            before: mark,
            ..Default::default()
        }
    }

    fn paragraph(&mut self, row: usize, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        let cell = if at == usize::MAX { usize::MAX } else { 0 };
        self.write_in(row, cell, at..at, false, w, cx)
    }

    /// Puts the caret into a line, or marks a part of it.
    fn write_in(
        &mut self,
        row: usize,
        cell: usize,
        marked: std::ops::Range<usize>,
        backwards: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.doc() else { return };
        let last = d.body.lines_len();
        if row >= last || !d.summary.editable {
            return;
        }
        // What has no words of its own is written beside.
        let row = if self.stands_alone(row) {
            let below = (row..last).find(|&r| !self.stands_alone(r));
            let Some(row) = below.or_else(|| (0..row).rev().find(|&r| !self.stands_alone(r)))
            else {
                return;
            };
            row
        } else {
            row
        };
        let line = self.take_line(row, cell);
        let text = line.words.text().to_owned();
        let end = text.floor_char_boundary(marked.end.min(text.len()));
        let start = text.floor_char_boundary(marked.start.min(end));
        let blank = last == 1 && line.before.is_empty() && !line.cell.is_some();
        let input = cx.new(|cx| {
            let mut field = TextareaState::new(w, cx)
                .auto_grow(1, 400)
                .placeholder(if blank { "Write a note" } else { "" })
                .default_value(text);
            field.set_selected_range_with_direction(start..end, backwards, cx);
            field.focus(w, cx);
            field
        });
        let Some(d) = self.doc_mut() else { return };
        d.row = row;
        d.writing = line;
        d.anchor = None;
        d.linking = None;
        d.growing = false;
        d.group = None;
        d.pressed = note::TypingTime::Untimed;
        d.list.scroll_to_reveal_item(row);
        let sub = cx.subscribe_in(&input, w, |s, input, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                s.written(input, w, cx)
            }
        });
        let mut selected = start..end;
        let selection = cx.observe(&input, move |s, input, cx| {
            let field = input.read(cx);
            let range = field.selected_range();
            if range != selected {
                let (caret, len) = (field.cursor(), field.text().len());
                if let Some(d) = s.doc_mut()
                    && let Some(anchor) = d.anchor
                    && d.input.as_ref().is_some_and(|i| i.0 == input)
                {
                    // It has to go on to the edge that the other lines are at.
                    let whole = if anchor.row < d.row {
                        range.start == 0 && caret == range.end
                    } else {
                        range.end == len && caret == range.start
                    };
                    if !whole {
                        d.anchor = None
                    }
                }
                let show = !range.is_empty() || !selected.is_empty();
                selected = range;
                if show {
                    cx.notify()
                }
            }
        });
        d.input = Some((input, [sub, selection]));
        cx.notify();
    }

    /// The field reports new words.
    fn written(&mut self, input: &Entity<TextareaState>, w: &mut Window, cx: &mut Context<Self>) {
        let (raw, caret) = {
            let input = input.read(cx);
            (input.value(), input.cursor())
        };
        let Some(d) = self.note_mut().doc.as_mut() else {
            return;
        };
        if d.input.as_ref().is_none_or(|i| i.0 != *input) {
            return;
        }
        let (range, added) = difference(d.writing.words.text(), &raw, caret);
        if range.is_empty() && added.is_empty() {
            return;
        }
        if let Some(anchor) = d.anchor {
            let added = added.to_owned();
            return self.write_over(anchor, range, &added, w, cx);
        }
        d.caret = range.end;
        if added.contains('\n') {
            let added = added.to_owned();
            return self.break_line(range, &added, w, cx);
        }
        let row = d.row;
        let code = d.in_code(row);
        let form = match d.writing.next.take() {
            _ if code => Form::default(),
            Some((at, form)) if at == range.start => form,
            _ => d.writing.words.form_for(&range),
        };
        let typed = added.chars().next_back();
        let with = Words::formed(added, form);
        d.writing.words.replace(range.clone(), with);
        #[cfg(target_os = "macos")]
        if cx.is_test() {
            d.pressed = note::TypingTime::Edit(cx.background_executor().now());
        }
        if !d.store(true) {
            self.paragraph(row, range.start, w, cx);
            return self.say("This note is too long", cx);
        }
        if !code && let Some(typed) = typed {
            self.settle_marks(typed, caret, w, cx)
        }
        self.keep_writing(cx)
    }

    fn keep_writing(&mut self, cx: &mut Context<Self>) {
        if self.note().error.is_none() {
            self.save_note(cx)
        }
        self.wrote(cx);
    }

    /// Marks someone types turn into what they mean at once. Undo brings the
    /// typed characters back.
    fn settle_marks(&mut self, typed: char, caret: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc_mut() else { return };
        let row = d.row;
        let line = &mut d.writing;
        let text = line.words.text();
        let Some(head) = text.get(..caret) else {
            return;
        };
        if line.cell.is_none() {
            let lead = words::lead(&line.before);
            let plain = lead.kind == Kind::Text;
            if plain && text == "---" {
                let below = d.lines(row, row);
                d.caret = caret;
                if d.change(below, "---\n", false) {
                    self.paragraph(row + 1, 0, w, cx);
                }
                return;
            }
            if plain && text == "```" {
                let here = d.lines(row, row);
                d.caret = caret;
                if d.change(here, "```\n\n```", false) {
                    self.paragraph(row + 1, 0, w, cx);
                }
                return;
            }
            let check = match head {
                "[] " | "[ ] " => Some("- [ ] "),
                "[x] " | "[X] " => Some("- [x] "),
                _ => None,
            }
            .filter(|_| plain || lead.kind == Kind::Bullet);
            let mark = check.or_else(|| {
                let own = words::lead(head);
                (plain && typed == ' ' && own.mark == head && !head.is_empty()).then_some(head)
            });
            if let Some(mark) = mark {
                let before = format!("{}{mark}", indent(&line.before));
                let grows = before.starts_with('#');
                line.words.replace(0..caret, Words::default());
                line.before = before;
                d.caret = caret;
                if d.store(false) {
                    d.renumber(row);
                    self.paragraph(row, 0, w, cx);
                    if let Some(d) = self.doc_mut() {
                        d.growing = grows;
                    }
                }
                return;
            }
        }
        if let Some((at, next)) = line.words.settle(caret) {
            d.caret = caret;
            if d.store(false) {
                let cell = d.writing.cell.unwrap_or(0);
                self.write_in(row, cell, at..at, false, w, cx);
                if let Some(d) = self.doc_mut() {
                    d.writing.next = Some((at, next));
                }
            }
        } else if typed.is_whitespace() && line.words.settle_address(caret) {
            #[cfg(windows)]
            {
                // Turning an address into a link belongs to the same key.
                d.pressed = d.group.unwrap_or_default();
            }
            d.store(true);
        }
    }

    /// Enter, or words with several lines from someone who dictates.
    fn break_line(
        &mut self,
        range: std::ops::Range<usize>,
        added: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.doc_mut() else { return };
        let row = d.row;
        let words = &d.writing.words;
        let mut left = words.slice(0..range.start);
        let right = words.slice(range.end..words.text().len());
        if let Some(cell) = d.writing.cell {
            return self.next_row(row, cell, w, cx);
        }
        let here = d.lines(row, row);
        if d.in_code(row) {
            let empty = left.is_empty() && right.is_empty();
            if added == "\n" && empty && d.fence(row + 1) {
                if d.fence(row - 1) {
                    return self.paragraph(row, 0, w, cx);
                }
                // An empty last line is how one leaves a piece of code.
                if d.change(here.start - 1..here.end, "", false) {
                    self.below(row, w, cx);
                }
                return self.keep_writing(cx);
            }
            let space = indent(left.text());
            let next = if added == "\n" {
                format!("\n{space}")
            } else {
                added.to_owned()
            };
            let whole = format!("{}{next}{}", left.text(), right.text());
            let rows = next.matches('\n').count();
            let at = next.len() - next.rfind('\n').map_or(0, |i| i + 1);
            if !d.change(here, &whole, false) {
                return self.too_long(w, cx);
            }
            self.paragraph(row + rows, at, w, cx);
            return self.keep_writing(cx);
        }
        if added != "\n" {
            // The field already has the words; the note takes them as lines.
            let source: Vec<_> = added.split('\n').map(|l| Words::plain(l).write()).collect();
            return self.insert_source(range, &source.join("\n"), w, cx);
        }
        let before = d.writing.before.clone();
        let lead = words::lead(&before);
        if left.is_empty() && right.is_empty() && (listed(lead.kind) || lead.kind == Kind::Quote) {
            // An empty line ends the list, one step at a time.
            return self.step_out(w, cx);
        }
        left.settle_address(left.text().len());
        let space = indent(&before);
        let (first, second) = match lead.kind {
            Kind::Head(_) if left.is_empty() => (String::new(), before.clone()),
            Kind::Head(_) | Kind::Text => (before.clone(), String::new()),
            Kind::Check(_) => (before.clone(), format!("{space}- [ ] ")),
            Kind::Number(n) => (before.clone(), format!("{space}{}. ", n + 1)),
            Kind::Bullet | Kind::Quote => (before.clone(), before.clone()),
        };
        let both = format!(
            "{}\n{}",
            words::line(&first, &left),
            words::line(&second, &right)
        );
        if !d.change(here, &both, false) {
            return self.too_long(w, cx);
        }
        d.renumber(row + 1);
        self.paragraph(row + 1, 0, w, cx);
        self.keep_writing(cx)
    }

    fn too_long(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.doc() {
            let (row, at) = (d.row, d.caret);
            self.paragraph(row, at, w, cx);
        }
        self.say("This note is too long", cx)
    }

    /// The next line one can write in, made where there is none.
    fn below(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc() else { return };
        let next = (row..d.body.lines_len()).find(|&r| !self.stands_alone(r));
        let Some(d) = self.doc_mut() else { return };
        let row = next.unwrap_or_else(|| {
            let end = d.body.len();
            d.put(end..end, "\n");
            d.body.lines_len() - 1
        });
        self.paragraph(row, 0, w, cx);
    }

    /// A list item goes one step left, and in the end is plain words.
    fn step_out(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let Some(d) = self.doc_mut() else { return };
        let row = d.row;
        d.caret = at;
        let before = d.writing.before.clone();
        d.writing.before = if indent(&before).is_empty() {
            String::new()
        } else {
            shallower(&before)
        };
        if d.store(false) {
            d.renumber_around(row);
            d.renumber(row);
            if indent(&before).is_empty() {
                d.hand_number(row, &before);
            }
        }
        self.paragraph(row, at, w, cx);
        self.keep_writing(cx)
    }

    fn step_in(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.caret(cx);
        let Some(d) = self.doc_mut() else { return };
        let row = d.row;
        // Only under something, and one step at a time.
        let above = row.checked_sub(1).map(|r| d.line(r));
        let above = above.as_deref().map(words::lead);
        let deep = words::lead(&d.writing.before).deep;
        if above.is_none_or(|a| !listed(a.kind) || a.deep < deep) || deep >= 6 {
            return;
        }
        d.caret = at;
        let mut before = format!("    {}", d.writing.before);
        if let Kind::Number(n) = words::lead(&before).kind {
            before = before.replacen(&n.to_string(), "1", 1);
        }
        d.writing.before = before;
        if d.store(false) {
            d.renumber(row);
            d.renumber_around(row);
        }
        self.paragraph(row, at, w, cx);
        self.keep_writing(cx)
    }

    /// Down one line of a table in the same column.
    fn next_row(&mut self, row: usize, cell: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc_mut() else { return };
        let mut next = row + 1;
        if next < d.body.lines_len() && words::rule(&d.line(next)) {
            next += 1;
        }
        let table = next < d.body.lines_len() && words::cells(&d.line(next)).is_some();
        if !table {
            let cells = words::cells(&d.line(row)).map_or(1, |c| c.len());
            let end = d.body.line_end_offset(next - 1);
            let line = format!("\n|{}", "  |".repeat(cells));
            if !d.change(end..end, &line, false) {
                return self.too_long(w, cx);
            }
        }
        self.write_in(next, cell, 0..0, false, w, cx);
        self.keep_writing(cx)
    }

    fn caret(&self, cx: &gpui::App) -> usize {
        self.field().map_or(0, |f| f.read(cx).cursor())
    }

    fn marked(&self, cx: &gpui::App) -> std::ops::Range<usize> {
        self.field().map_or(0..0, |f| f.read(cx).selected_range())
    }

    /// The first and last place of a selection over several lines.
    fn chosen(&self, cx: &gpui::App) -> Option<(Spot, Spot)> {
        let d = self.doc()?;
        let head = Spot {
            row: d.row,
            at: self.caret(cx),
        };
        let anchor = d.anchor?;
        Some((anchor.min(head), anchor.max(head)))
    }

    /// Marks from one place to another, over any number of lines.
    fn mark_words(&mut self, anchor: Spot, head: Spot, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc() else { return };
        if anchor.row == head.row {
            let cell = d.writing.cell.unwrap_or(0);
            let range = anchor.at.min(head.at)..anchor.at.max(head.at);
            return self.write_in(head.row, cell, range, head.at < anchor.at, w, cx);
        }
        let down = head.row > anchor.row;
        let rows = d.body.lines_len();
        let row = if down {
            (anchor.row + 1..=head.row.min(rows - 1))
                .rev()
                .find(|&r| !self.stands_alone(r))
        } else {
            (head.row..anchor.row).find(|&r| !self.stands_alone(r))
        };
        let Some(row) = row else { return };
        let at = if row == head.row {
            head.at
        } else if down {
            usize::MAX
        } else {
            0
        };
        if self
            .doc()
            .is_some_and(|d| d.row == row && d.input.is_some())
        {
            // The same field goes on, so that nothing blinks while one drags.
            if let Some(field) = self.field() {
                field.update(cx, |f, cx| {
                    let len = f.value().len();
                    let at = f.value().floor_char_boundary(at.min(len));
                    let range = if down { 0..at } else { at..len };
                    f.set_selected_range_with_direction(range, !down, cx);
                });
            }
        } else if down {
            self.write_in(row, usize::MAX, 0..at, false, w, cx)
        } else {
            self.write_in(row, 0, at..usize::MAX, true, w, cx)
        }
        if let Some(d) = self.doc_mut() {
            d.anchor = Some(anchor);
        }
        cx.notify()
    }

    /// Words take the place of a selection over several lines.
    fn write_over(
        &mut self,
        anchor: Spot,
        range: std::ops::Range<usize>,
        added: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.doc() else { return };
        let row = d.row;
        let other = self.take_line(anchor.row, 0);
        let Some(d) = self.doc_mut() else { return };
        let here = std::mem::take(&mut d.writing);
        let whole = |line: &Line, part: std::ops::Range<usize>| line.words.slice(part);
        let (first, last, before, mut left, right) = if anchor.row < row {
            let rest = whole(&here, range.end..here.words.text().len());
            let left = whole(&other, 0..anchor.at);
            (anchor.row, row, other.before, left, rest)
        } else {
            let rest = whole(&other, anchor.at..other.words.text().len());
            let left = whole(&here, 0..range.start);
            (row, anchor.row, here.before, left, rest)
        };
        d.anchor = None;
        d.caret = range.end;
        let form = left.form_for(&(left.text().len()..left.text().len()));
        let inside = (d.in_code(first), d.in_code(last));
        let fences = d.fences.iter().filter(|r| (first..=last).contains(*r));
        let odd = fences.count() % 2 == 1;
        let mut lines = added.split('\n');
        left.push(Words::formed(lines.next().unwrap_or_default(), form));
        let mut out = String::new();
        let mut rows = 0;
        for next in lines {
            out.push_str(&if inside.0 {
                left.text().to_owned()
            } else {
                words::line(if rows == 0 { &before } else { "" }, &left)
            });
            out.push('\n');
            rows += 1;
            left = Words::plain(next);
        }
        let mark = if rows == 0 { before.as_str() } else { "" };
        let at = left.text().len();
        let raw = |words: &Words| words.text().to_owned();
        match (inside, odd) {
            // A piece of code keeps its end, or its beginning.
            ((true, false), true) => {
                out.push_str(&format!("{}\n```\n{}", raw(&left), words::line("", &right)));
            }
            ((false, true), true) => {
                out.push_str(&format!(
                    "{}\n```\n{}",
                    words::line(mark, &left),
                    raw(&right)
                ));
            }
            ((true, _), _) => {
                left.push(right);
                out.push_str(&raw(&left));
            }
            _ => {
                left.push(right);
                out.push_str(&words::line(mark, &left));
            }
        }
        let place = d.lines(first, last);
        if !d.change(place, &out, false) {
            return self.too_long(w, cx);
        }
        d.renumber(first);
        self.paragraph(first + rows, at, w, cx);
        self.keep_writing(cx)
    }

    /// Takes away what is marked. False where nothing is.
    fn take_marked(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let range = self.marked(cx);
        let Some(d) = self.doc_mut() else {
            return false;
        };
        if let Some(anchor) = d.anchor {
            self.write_over(anchor, range, "", w, cx);
            return true;
        }
        if range.is_empty() {
            return false;
        }
        d.caret = range.end;
        d.writing.words.replace(range.clone(), Words::default());
        d.store(false);
        let (row, cell) = (d.row, d.writing.cell.unwrap_or(0));
        self.write_in(row, cell, range.start..range.start, false, w, cx);
        self.keep_writing(cx);
        true
    }

    /// The marked words for the clipboard: as anyone reads them, and with
    /// their form for another note.
    fn copied(&self, cx: &gpui::App) -> Option<(String, String)> {
        let d = self.doc()?;
        let Some((from, to)) = self.chosen(cx) else {
            let part = d.writing.words.slice(self.marked(cx));
            let form = if d.in_code(d.row) {
                part.text().to_owned()
            } else {
                part.write()
            };
            return (!part.is_empty()).then(|| (part.text().to_owned(), form));
        };
        let (mut plain, mut form) = (vec![], vec![]);
        for row in from.row..=to.row {
            let source = d.line(row);
            if d.fence(row) {
                form.push(source);
                continue;
            }
            if self.stands_alone(row) || words::cells(&source).is_some() && !d.in_code(row) {
                if let Some((url, _)) = self.lone_page(&source) {
                    plain.push(url);
                } else if let Some(cells) = words::cells(&source).filter(|_| !words::rule(&source))
                {
                    let cells = cells.into_iter().map(|c| self.read_words(&source[c]));
                    let cells: Vec<_> = cells.map(|c| c.text().to_owned()).collect();
                    plain.push(cells.join("\t"));
                }
                form.push(source);
                continue;
            }
            let line = self.take_line(row, 0);
            let len = line.words.text().len();
            let start = if row == from.row { from.at } else { 0 };
            let end = if row == to.row { to.at } else { len };
            let part = line.words.slice(start..end);
            let mark = if start == 0 { line.before.as_str() } else { "" };
            let lead = words::lead(mark);
            let shown = match lead.kind {
                Kind::Bullet | Kind::Check(_) => format!("{}- ", indent(mark)),
                Kind::Number(_) => mark.to_owned(),
                _ => String::new(),
            };
            plain.push(format!("{shown}{}", part.text()));
            form.push(if d.in_code(row) {
                part.text().to_owned()
            } else {
                words::line(mark, &part)
            });
        }
        Some((plain.join("\n"), form.join("\n")))
    }

    fn copy_marked(&mut self, cut: bool, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((plain, form)) = self.copied(cx) else {
            return false;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string_with_metadata(
            plain,
            format!("{COPIED}{form}"),
        ));
        if cut {
            self.take_marked(w, cx);
        }
        true
    }

    /// Whatever is on the clipboard, where one writes.
    fn paste_here(&mut self, item: &gpui::ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = item.text().filter(|t| !t.is_empty()) else {
            return self.paste_picture(item, w, cx);
        };
        let text = clean(&text);
        if text.len() > MAX_NOTE_BYTES {
            return self.say("This note is too long", cx);
        }
        if self.doc().is_some_and(|d| d.anchor.is_some()) {
            self.take_marked(w, cx);
        }
        let range = self.marked(cx);
        let Some(d) = self.doc_mut() else { return };
        d.caret = range.end;
        let formed = item.metadata().and_then(|m| m.strip_prefix(COPIED));
        if d.in_code(d.row) {
            return self.break_line(range, &text, w, cx);
        }
        let text = formed.map(clean).unwrap_or(text);
        if words::web(text.trim()) {
            let to = text.trim().to_owned();
            if !range.is_empty() {
                // An address over marked words links them.
                return self.link_words(range, Some(to), w, cx);
            }
            return self.insert_source(range, &format!("<{to}>"), w, cx);
        }
        self.insert_source(range, &text, w, cx)
    }

    /// Lines of Markdown go in where the caret is.
    fn insert_source(
        &mut self,
        range: std::ops::Range<usize>,
        source: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines: Vec<&str> = source.split('\n').collect();
        let read = |s: &Self, line: &str| {
            let lead = words::lead(line);
            (lead.mark.to_owned(), s.read_words(&line[lead.mark.len()..]))
        };
        let firsts = read(self, lines[0]);
        let end = lines[lines.len() - 1];
        let lasts = read(self, end);
        let raw_first = words::stands(lines[0]) || lines[0].starts_with("![");
        let inline = self.read_words(lines[0]);
        let Some(d) = self.doc_mut() else { return };
        let row = d.row;
        let words = &d.writing.words;
        let left = words.slice(0..range.start);
        let right = words.slice(range.end..words.text().len());
        let before = d.writing.before.clone();
        let empty = left.is_empty() && (before.is_empty() || !firsts.0.is_empty());
        if d.writing.cell.is_some() || lines.len() == 1 && !raw_first {
            let mut with = if d.writing.cell.is_some() {
                self.read_words(&source.replace('\n', " "))
            } else if empty && right.is_empty() {
                d.writing.before = firsts.0;
                firsts.1
            } else {
                inline
            };
            let Some(d) = self.doc_mut() else { return };
            let mut at = left.text().len() + with.text().len();
            // A page alone on its line becomes a card, and one writes below it.
            let card = d.writing.before.is_empty()
                && d.writing.cell.is_none()
                && left.is_empty()
                && right.is_empty()
                && with
                    .link_at(0)
                    .is_some_and(|(r, _)| r.len() == with.text().len());
            d.writing.words = left;
            d.writing.words.push(std::mem::take(&mut with));
            d.writing.words.push(right);
            if !d.store(false) {
                return self.too_long(w, cx);
            }
            let cell = d.writing.cell.unwrap_or(0);
            if card && self.stands_alone(row) {
                self.below(row + 1, w, cx);
            } else {
                at = at.min(self.take_line(row, cell).words.text().len());
                self.write_in(row, cell, at..at, false, w, cx);
            }
            return self.keep_writing(cx);
        }
        let mut out: Vec<String> = vec![];
        if empty {
            out.push(lines[0].to_owned());
        } else if raw_first {
            out.push(words::line(&before, &left));
            out.push(lines[0].to_owned());
        } else {
            let mut left = left;
            left.push(firsts.1);
            out.push(words::line(&before, &left));
        }
        let middle = lines.iter().skip(1).take(lines.len().saturating_sub(2));
        out.extend(middle.map(|l| (*l).to_owned()));
        let open = lines.iter().filter(|l| words::fence(l)).count() % 2 == 1;
        let mut at = 0;
        if lines.len() > 1 && !open && !words::stands(end) && !end.starts_with("![") {
            let mut last = lasts.1;
            at = last.text().len();
            last.push(right);
            out.push(words::line(&lasts.0, &last));
        } else {
            if lines.len() > 1 {
                out.push(end.to_owned());
            }
            if open {
                out.push("```".to_owned());
            }
            // A line of its own for what stood behind the caret.
            out.push(words::line("", &right));
        }
        let rows = out.len() - 1;
        let here = d.lines(row, row);
        if !d.change(here, &out.join("\n"), false) {
            return self.too_long(w, cx);
        }
        self.paragraph(row + rows, at, w, cx);
        self.keep_writing(cx)
    }

    /// Whether everything marked has this form.
    fn has_face(&self, face: Face, cx: &gpui::App) -> bool {
        if let Some((from, to)) = self.chosen(cx) {
            let mut any = false;
            for (row, part) in self.marked_parts(from, to) {
                let line = self.take_line(row, 0);
                if !line.words.text()[part.clone()].trim().is_empty() {
                    if !line.words.has(&part, face) {
                        return false;
                    }
                    any = true;
                }
            }
            return any;
        }
        let Some(d) = self.doc() else { return false };
        d.writing.words.has(&self.marked(cx), face)
    }

    /// The marked part of each line that has words.
    fn marked_parts(&self, from: Spot, to: Spot) -> Vec<(usize, std::ops::Range<usize>)> {
        let Some(d) = self.doc() else { return vec![] };
        (from.row..=to.row.min(from.row + 4000))
            .filter(|&row| {
                !self.stands_alone(row) && !d.in_code(row) && !d.line(row).starts_with('|')
            })
            .map(|row| {
                let len = self.take_line(row, 0).words.text().len();
                let start = if row == from.row { from.at.min(len) } else { 0 };
                let end = if row == to.row { to.at.min(len) } else { len };
                (row, start..end.max(start))
            })
            .collect()
    }

    fn toggle_face(&mut self, face: Face, w: &mut Window, cx: &mut Context<Self>) {
        let on = !self.has_face(face, cx);
        if let Some((from, to)) = self.chosen(cx) {
            let parts = self.marked_parts(from, to);
            return self.rewrite(from, to, w, cx, |s, row| {
                let mut line = s.take_line(row, 0);
                if let Some((_, part)) = parts.iter().find(|p| p.0 == row) {
                    line.words.set(part.clone(), face, on);
                }
                line
            });
        }
        let range = self.marked(cx);
        let Some(d) = self.doc_mut() else { return };
        if d.in_code(d.row) {
            return;
        }
        if range.is_empty() {
            // The next words get it.
            let at = range.start;
            let next = d.writing.next.take().filter(|(place, _)| *place == at);
            let mut form = next.map_or_else(|| d.writing.words.form_for(&range), |n| n.1);
            form.set(face, !form.has(face));
            d.writing.next = Some((at, form));
            return;
        }
        d.caret = range.end;
        d.writing.words.set(range, face, on);
        d.store(false);
        self.keep_writing(cx);
        cx.notify()
    }

    /// Every line of a selection is written anew, and stays marked.
    fn rewrite(
        &mut self,
        from: Spot,
        to: Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
        line: impl Fn(&Self, usize) -> Line,
    ) {
        let rows: Vec<_> = (from.row..=to.row)
            .map(|row| {
                let Some(d) = self.doc() else {
                    return String::new();
                };
                let source = d.line(row);
                if self.stands_alone(row) || d.in_code(row) || source.starts_with('|') {
                    return source;
                }
                let line = line(self, row);
                words::line(&line.before, &line.words)
            })
            .collect();
        let caret = self.caret(cx);
        let Some(d) = self.doc_mut() else { return };
        let backwards = d.anchor.is_some_and(|a| a.row > d.row);
        d.caret = caret;
        let place = d.lines(from.row, to.row);
        if !d.change(place, &rows.join("\n"), false) {
            return self.too_long(w, cx);
        }
        d.renumber(from.row);
        d.input = None;
        if backwards {
            self.mark_words(to, from, w, cx)
        } else {
            self.mark_words(from, to, w, cx)
        }
        self.keep_writing(cx)
    }

    /// The kind every marked line has, if it is one.
    fn kind_marked(&self, cx: &gpui::App) -> Option<Kind> {
        let plain = |kind| match kind {
            Kind::Number(_) => Kind::Number(1),
            Kind::Check(_) => Kind::Check(false),
            other => other,
        };
        let d = self.doc()?;
        let Some((from, to)) = self.chosen(cx) else {
            return Some(plain(words::lead(&d.writing.before).kind));
        };
        let mut kinds = self
            .marked_parts(from, to)
            .into_iter()
            .map(|(row, _)| plain(words::lead(&d.line(row)).kind));
        let first = kinds.next()?;
        kinds.all(|kind| kind == first).then_some(first)
    }

    /// Makes the lines one is in a heading, a list or plain again.
    fn set_block(&mut self, mark: &str, w: &mut Window, cx: &mut Context<Self>) {
        let wanted = words::lead(mark).kind;
        let same = |kind: Kind| match (kind, wanted) {
            (Kind::Number(_), Kind::Number(_)) => true,
            (Kind::Check(_), Kind::Check(false)) => true,
            (a, b) => a == b,
        };
        if let Some((from, to)) = self.chosen(cx) {
            let all = self.kind_marked(cx).is_some_and(same);
            return self.rewrite(from, to, w, cx, |s, row| {
                let mut line = s.take_line(row, 0);
                if all {
                    line.before.clear();
                } else if !line.words.is_empty()
                    && !(listed(wanted) && same(words::lead(&line.before).kind))
                {
                    line.before = remark(&line.before, mark);
                }
                line
            });
        }
        let at = self.caret(cx);
        let marked = self.marked(cx);
        let Some(d) = self.doc_mut() else { return };
        if d.writing.cell.is_some() || d.in_code(d.row) {
            return;
        }
        let row = d.row;
        d.caret = at;
        d.writing.before = if same(words::lead(&d.writing.before).kind) {
            String::new()
        } else {
            remark(&d.writing.before, mark)
        };
        if d.store(false) {
            d.renumber(row);
        }
        self.write_in(row, 0, marked.clone(), at == marked.start, w, cx);
        self.keep_writing(cx)
    }

    /// Gives the marked words an address, or takes it away.
    fn link_words(
        &mut self,
        range: std::ops::Range<usize>,
        to: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.doc_mut() else { return };
        let (row, cell) = (d.row, d.writing.cell.unwrap_or(0));
        d.caret = range.end;
        let link = to.map(|to| Link {
            to,
            ..Default::default()
        });
        let end = if range.is_empty() {
            let Some(link) = link else { return };
            let form = Form {
                link: Some(link.clone()),
                ..Default::default()
            };
            d.writing
                .words
                .replace(range.clone(), Words::formed(link.to.as_str(), form));
            range.start + link.to.len()
        } else {
            d.writing.words.set_link(range.clone(), link);
            range.end
        };
        d.store(false);
        self.write_in(row, cell, end..end, false, w, cx);
        self.keep_writing(cx)
    }

    /// Asks for the address the marked words lead to.
    fn ask_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut range = self.marked(cx);
        let Some(d) = self.doc() else { return };
        if d.anchor.is_some() || d.in_code(d.row) {
            return;
        }
        let link = d.writing.words.link_at(range.start);
        let link = link.map(|(whole, link)| (whole, link.to.clone()));
        let mut to = String::new();
        if let Some((whole, there)) = link {
            range = whole;
            to = there;
        } else if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
            && words::web(text.trim())
        {
            to = text.trim().to_owned();
        }
        let field = cx.new(|cx| {
            let mut field = inline::InputState::new(w, cx)
                .placeholder("Address")
                .default_value(to.clone());
            field.set_selected_range(0..to.len(), cx);
            field.focus(w, cx);
            field
        });
        let sub = cx.subscribe_in(&field, w, |s, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let to = field.read(cx).value().trim().to_owned();
                s.take_link(&to, w, cx)
            }
        });
        if let Some(d) = self.doc_mut() {
            d.linking = Some((field, range, sub));
        }
        cx.notify()
    }

    fn take_link(&mut self, to: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, range, _)) = self.doc_mut().and_then(|d| d.linking.take()) else {
            return;
        };
        if to.is_empty() {
            return self.link_words(range, None, w, cx);
        }
        let own = ["page:", "note:", "task:", "workspace:", "image:", "mailto:"];
        let whole = if words::web(to) || own.iter().any(|kind| to.starts_with(kind)) {
            to.to_owned()
        } else {
            format!("https://{to}")
        };
        if !whole.contains('.') && words::web(&whole) || !words::web(&whole) && whole != to {
            self.say("This isn’t an address", cx);
            return self.end_link(range, w, cx);
        }
        self.link_words(range, Some(whole), w, cx)
    }

    /// Back to the words, with nothing changed.
    fn end_link(&mut self, range: std::ops::Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc() else { return };
        let (row, cell) = (d.row, d.writing.cell.unwrap_or(0));
        self.write_in(row, cell, range, false, w, cx)
    }

    /// Ticks or unticks a line.
    fn tick_line(&mut self, row: usize, done: bool, cx: &mut Context<Self>) {
        let Some(d) = self.doc_mut() else { return };
        let line = d.line(row);
        let lead = words::lead(&line);
        if !matches!(lead.kind, Kind::Check(_)) {
            return;
        }
        let at = d.body.line_start_offset(row) + lead.mark.len() - 3;
        let sign = if done { "x" } else { " " };
        d.checked = done.then_some(row);
        if d.change(at..at + 1, sign, false) {
            if d.row == row && d.input.is_some() {
                let i = d.writing.before.len() - 3;
                d.writing.before.replace_range(i..i + 1, sign);
            }
            self.save_note(cx);
        }
        cx.notify()
    }

    /// Where the caret goes in a line above or below, under where it stands.
    fn caret_under(&self, row: usize, up: bool, cx: &gpui::App) -> usize {
        let caret = self.caret(cx);
        let Some(d) = self.doc() else { return caret };
        let places = d.places.borrow();
        let x = self
            .field()
            .and_then(|f| f.read(cx).prepaint_caret_geometry())
            .map(|g| g.cursor_bounds().left());
        let (Some(x), Some(layout)) = (x, places.get(&row)) else {
            return caret;
        };
        let bounds = layout.bounds();
        let half = layout.line_height() / 2.;
        let y = if up {
            bounds.bottom() - half
        } else {
            bounds.top() + half
        };
        match layout.index_for_position(gpui::point(x, y)) {
            Ok(at) | Err(at) => at,
        }
    }

    /// Whether the caret is on the first or the last visible line of its words.
    fn at_edge(&self, up: bool, cx: &gpui::App) -> bool {
        let Some(field) = self.field() else {
            return true;
        };
        let field = field.read(cx);
        let Some(g) = field.prepaint_caret_geometry() else {
            return true;
        };
        let (caret, bounds) = (g.cursor_bounds(), field.input_bounds());
        let room = g.line_height() * 0.8;
        if up {
            caret.top() - bounds.top() < room
        } else {
            bounds.bottom() - caret.bottom() < room
        }
    }

    /// A key the field would keep to itself. False leaves it to the field.
    fn go(&mut self, go: Go, w: &mut Window, cx: &mut Context<Self>) -> bool {
        // Bound deletion actions run before key capture.
        #[cfg(windows)]
        if matches!(go, Go::Back | Go::Forward)
            && let Some(d) = self.doc_mut()
        {
            d.pressed = note::TypingTime::key(cx);
        }
        let caret = self.caret(cx);
        let marked = self.marked(cx);
        let Some(field) = self.field() else {
            return false;
        };
        if field.read(cx).is_composing() {
            return false;
        }
        let Some(d) = self.doc() else { return false };
        let (row, rows, len) = (d.row, d.body.lines_len(), d.writing.words.text().len());
        let above = (0..row).rev().find(|&r| !self.stands_alone(r));
        let below = (row + 1..rows).find(|&r| !self.stands_alone(r));
        let anchor = d.anchor;
        let head = Spot { row, at: caret };
        let from = anchor.unwrap_or(Spot {
            row,
            at: if caret == marked.start {
                marked.end
            } else {
                marked.start
            },
        });
        // Any plain step ends a selection over several lines.
        if let Some(anchor) = anchor
            && matches!(go, Go::Up | Go::Down | Go::Left | Go::Right)
        {
            let to = match go {
                Go::Up | Go::Left => anchor.min(head),
                _ => anchor.max(head),
            };
            self.paragraph(to.row, to.at, w, cx);
            return true;
        }
        match go {
            Go::Up | Go::Down => {
                let up = go == Go::Up;
                let Some(next) = (if up { above } else { below }) else {
                    return false;
                };
                if !self.at_edge(up, cx) {
                    return false;
                }
                let at = self.caret_under(next, up, cx);
                let cell = d.writing.cell.unwrap_or(0);
                self.write_in(next, cell, at..at, false, w, cx);
                true
            }
            Go::Left if caret == 0 && marked.is_empty() => {
                if let Some(cell) = d.writing.cell.filter(|c| *c > 0) {
                    self.write_in(row, cell - 1, usize::MAX..usize::MAX, false, w, cx);
                } else if let Some(above) = above {
                    self.paragraph(above, usize::MAX, w, cx);
                }
                true
            }
            Go::Right if caret == len && marked.is_empty() => {
                let cells = d.writing.cell.and_then(|_| words::cells(&d.line(row)));
                let last = cells.map_or(0, |c| c.len().saturating_sub(1));
                if let Some(cell) = d.writing.cell.filter(|c| *c < last) {
                    self.write_in(row, cell + 1, 0..0, false, w, cx);
                } else if let Some(below) = below {
                    self.paragraph(below, 0, w, cx);
                }
                true
            }
            Go::MoreUp | Go::MoreLeft => {
                let edge = if go == Go::MoreUp {
                    self.at_edge(true, cx)
                } else {
                    caret == 0
                };
                let Some(above) = above.filter(|_| edge && d.writing.cell.is_none()) else {
                    return false;
                };
                let at = if go == Go::MoreUp {
                    self.caret_under(above, true, cx)
                } else {
                    usize::MAX
                };
                self.mark_words(from, self.line_spot(above, at), w, cx);
                true
            }
            Go::MoreDown | Go::MoreRight => {
                let edge = if go == Go::MoreDown {
                    self.at_edge(false, cx)
                } else {
                    caret == len
                };
                let Some(below) = below.filter(|_| edge && d.writing.cell.is_none()) else {
                    return false;
                };
                let at = if go == Go::MoreDown {
                    self.caret_under(below, false, cx)
                } else {
                    0
                };
                self.mark_words(from, self.line_spot(below, at), w, cx);
                true
            }
            Go::Top | Go::Bottom | Go::MoreTop | Go::MoreBottom | Go::All => {
                let first = (0..rows).find(|&r| !self.stands_alone(r)).unwrap_or(0);
                let last = (0..rows).rev().find(|&r| !self.stands_alone(r));
                let first = Spot { row: first, at: 0 };
                let last = self.line_spot(last.unwrap_or(0), usize::MAX);
                match go {
                    Go::Top => self.paragraph(first.row, 0, w, cx),
                    Go::Bottom => self.paragraph(last.row, last.at, w, cx),
                    Go::MoreTop => self.mark_words(from, first, w, cx),
                    Go::MoreBottom => self.mark_words(from, last, w, cx),
                    _ => self.mark_words(first, last, w, cx),
                }
                true
            }
            Go::Else => {
                if anchor.is_some()
                    && let Some(d) = self.doc_mut()
                {
                    d.anchor = None;
                    cx.notify()
                }
                false
            }
            Go::Back if anchor.is_some() => self.take_marked(w, cx),
            Go::Forward if anchor.is_some() => self.take_marked(w, cx),
            Go::Back if caret == 0 && marked.is_empty() => {
                self.join_above(above, w, cx);
                true
            }
            Go::Forward if caret == len && marked.is_empty() => {
                self.join_below(w, cx);
                true
            }
            Go::In | Go::Out => {
                if let Some(cell) = d.writing.cell {
                    let cells = words::cells(&d.line(row)).map_or(1, |c| c.len());
                    if go == Go::In && cell + 1 < cells {
                        self.write_in(row, cell + 1, 0..usize::MAX, false, w, cx);
                    } else if go == Go::In {
                        self.next_row(row, 0, w, cx);
                    } else if cell > 0 {
                        self.write_in(row, cell - 1, 0..usize::MAX, false, w, cx);
                    } else if let Some(above) = above {
                        self.paragraph(above, usize::MAX, w, cx);
                    }
                    return true;
                }
                if !listed(words::lead(&d.writing.before).kind) {
                    return !d.in_code(row);
                }
                if go == Go::In {
                    self.step_in(w, cx)
                } else if words::lead(&d.writing.before).deep > 0 {
                    self.step_out(w, cx)
                }
                true
            }
            _ => false,
        }
    }

    fn line_spot(&self, row: usize, at: usize) -> Spot {
        let len = self.take_line(row, 0).words.text().len();
        Spot {
            row,
            at: at.min(len),
        }
    }

    /// Backspace before the first word.
    fn join_above(&mut self, above: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc() else { return };
        let row = d.row;
        if let Some(cell) = d.writing.cell {
            let empty = words::cells(&d.line(row))
                .is_some_and(|cells| cells.iter().all(std::ops::Range::is_empty));
            let first = row == 0 || words::cells(&d.line(row - 1)).is_none();
            if cell > 0 {
                self.write_in(row, cell - 1, usize::MAX..usize::MAX, false, w, cx);
            } else if empty && !first {
                self.drop_line(row, cx);
                self.paragraph(row - 1, usize::MAX, w, cx);
            }
            return;
        }
        if !d.writing.before.is_empty() {
            // First it is only words again, then it joins the line above.
            return self.step_out(w, cx);
        }
        if row == 0 {
            return;
        }
        if d.in_code(row) && d.fence(row - 1) {
            return self.apply_block("", false, w, cx);
        }
        if d.fence(row - 1) && row > 1 && d.fence(row - 2) && d.in_code(row - 1) {
            // A piece of code with nothing in it goes as one.
            self.drop_line(row - 1, cx);
            self.drop_line(row - 2, cx);
            return self.paragraph(row - 2, 0, w, cx);
        }
        let empty = d.writing.words.is_empty();
        let table = words::cells(&d.line(row - 1)).is_some() && !d.in_code(row - 1);
        if d.fence(row - 1) || table {
            // Into what stands above, not through its edge.
            if empty && row + 1 < d.body.lines_len() {
                self.drop_line(row, cx);
            }
            if let Some(above) = above {
                self.paragraph(above, usize::MAX, w, cx);
            }
            return;
        }
        if self.stands_alone(row - 1) {
            self.drop_line(row - 1, cx);
            return self.paragraph(row - 1, 0, w, cx);
        }
        let mut line = self.take_line(row - 1, 0);
        let at = line.words.text().len();
        let Some(d) = self.doc_mut() else { return };
        d.caret = 0;
        line.words.push(d.writing.words.clone());
        let whole = if d.in_code(row) {
            line.words.text().to_owned()
        } else {
            words::line(&line.before, &line.words)
        };
        let place = d.lines(row - 1, row);
        if d.change(place, &whole, false) {
            self.paragraph(row - 1, at, w, cx);
            self.keep_writing(cx)
        }
    }

    /// Delete behind the last word.
    fn join_below(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc() else { return };
        let row = d.row;
        let at = d.writing.words.text().len();
        if d.writing.cell.is_some() || row + 1 >= d.body.lines_len() {
            return;
        }
        let table = words::cells(&d.line(row + 1)).is_some() && !d.in_code(row + 1);
        if d.fence(row + 1) || table {
            return;
        }
        if self.stands_alone(row + 1) {
            self.drop_line(row + 1, cx);
            return self.paragraph(row, at, w, cx);
        }
        let next = self.take_line(row + 1, 0);
        let Some(d) = self.doc_mut() else { return };
        d.caret = at;
        d.writing.words.push(next.words);
        let whole = if d.in_code(row) {
            d.writing.words.text().to_owned()
        } else {
            words::line(&d.writing.before, &d.writing.words)
        };
        let place = d.lines(row, row + 1);
        if d.change(place, &whole, false) {
            self.paragraph(row, at, w, cx);
            self.keep_writing(cx)
        }
    }

    /// Where in the words of a line the pointer is.
    fn pointed(&self, row: usize, at: gpui::Point<gpui::Pixels>, cx: &gpui::App) -> usize {
        let Some(d) = self.doc() else { return 0 };
        if d.row == row
            && let Some(field) = self.field()
        {
            return field.read(cx).index_for_mouse_position(at).0;
        }
        let places = d.places.borrow();
        let Some(layout) = places.get(&row) else {
            return usize::MAX;
        };
        match layout.index_for_position(at) {
            Ok(at) | Err(at) => at,
        }
    }

    /// The pointer goes down on words that nobody writes in yet.
    fn press_words(
        &mut self,
        row: usize,
        cell: usize,
        e: &gpui::MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = if cell == 0 {
            self.pointed(row, e.position, cx)
        } else {
            usize::MAX
        };
        w.prevent_default();
        let head = Spot {
            row,
            at: self.line_spot(row, at).at,
        };
        if e.modifiers.shift
            && let Some(d) = self.doc().filter(|d| d.input.is_some())
        {
            let from = d.anchor.unwrap_or(Spot {
                row: d.row,
                at: self.marked(cx).start,
            });
            return self.mark_words(from, head, w, cx);
        }
        self.write_in(row, cell, at..at, false, w, cx);
        if let Some(d) = self.doc_mut() {
            d.press = Some((head, false));
        }
    }

    /// The pointer goes down on the line one writes in.
    fn press_line(
        &mut self,
        row: usize,
        e: &gpui::MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.pointed(row, e.position, cx);
        let Some(d) = self.doc_mut() else { return };
        d.linking = None;
        if e.button != gpui::MouseButton::Left {
            return;
        }
        if e.modifiers.secondary(cx)
            && let Some((_, link)) = d.writing.words.link_at(at)
        {
            let to = link.to.clone();
            w.prevent_default();
            cx.stop_propagation();
            return self.follow(&to, w, cx);
        }
        if e.modifiers.shift {
            if let Some(anchor) = d.anchor {
                w.prevent_default();
                cx.stop_propagation();
                self.mark_words(anchor, Spot { row, at }, w, cx)
            }
            return;
        }
        d.anchor = None;
        d.press = Some((Spot { row, at }, true));
        cx.notify()
    }

    /// The pointer goes on with its button down.
    fn drag_words(
        &mut self,
        row: usize,
        e: &gpui::MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.doc_mut() else { return };
        let Some((from, own)) = d.press else { return };
        if e.pressed_button != Some(gpui::MouseButton::Left) {
            d.press = None;
            return cx.notify();
        }
        if d.writing.cell.is_some() {
            return;
        }
        let back = d.row == row && from.row == row;
        // Within one line that was pressed itself, the field marks its words.
        if back && own && d.anchor.is_none() {
            return;
        }
        let at = self.pointed(row, e.position, cx);
        let head = self.line_spot(row, at);
        if back
            && self.doc().is_some_and(|d| d.anchor.is_none())
            && let Some(field) = self.field()
        {
            let range = from.at.min(head.at)..from.at.max(head.at);
            field.update(cx, |f, cx| {
                if f.selected_range() != range {
                    f.set_selected_range_with_direction(range, head.at < from.at, cx)
                }
            });
            return;
        }
        self.mark_words(from, head, w, cx);
        if let Some(d) = self.doc_mut() {
            d.press = Some((from, false));
        }
    }
}

impl<T: Desk> Writes for T {}

/// How this note knows its own words on the clipboard.
const COPIED: &str = "zephium-note\n";

fn shallower(mark: &str) -> String {
    let space = indent(mark);
    let cut = if space.ends_with('\t') {
        1
    } else {
        let run = space.len() - space.trim_end_matches(' ').len();
        run.min(4)
    };
    format!("{}{}", &space[..space.len() - cut], &mark[space.len()..])
}

/// Another kind of line, as deep as it was where both are lists.
pub(super) fn remark(before: &str, mark: &str) -> String {
    let deep = listed(words::lead(before).kind) && listed(words::lead(mark).kind);
    format!("{}{mark}", if deep { indent(before) } else { "" })
}

impl Document {
    /// The list an item left goes on without it.
    pub(super) fn renumber_around(&mut self, row: usize) {
        let first = (0..row).rev().take_while(|&r| {
            let line = self.line(r);
            listed(words::lead(&line).kind)
        });
        let Some(first) = first.last() else { return };
        self.renumber(first);
    }
}
