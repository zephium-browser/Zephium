//! One line of a note as a person sees it: its words, and beside them what
//! the marks in the file say about them. The file stays Markdown; nobody has
//! to read or write a mark.
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub to: String,
    pub title: String,
    /// The name shown for a bare address, which the file keeps as it is.
    pub shown: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Bold,
    Italic,
    Strike,
    Code,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub picture: bool,
    pub link: Option<Link>,
}

impl Form {
    pub fn has(&self, face: Face) -> bool {
        match face {
            Face::Bold => self.bold,
            Face::Italic => self.italic,
            Face::Strike => self.strike,
            Face::Code => self.code,
        }
    }
    pub fn set(&mut self, face: Face, on: bool) {
        *match face {
            Face::Bold => &mut self.bold,
            Face::Italic => &mut self.italic,
            Face::Strike => &mut self.strike,
            Face::Code => &mut self.code,
        } = on;
    }
    fn common(&self, other: &Self) -> Self {
        Self {
            bold: self.bold && other.bold,
            italic: self.italic && other.italic,
            strike: self.strike && other.strike,
            code: false,
            picture: self.picture && self.link == other.link,
            link: self.link.clone().filter(|_| self.link == other.link),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    text: String,
    /// The end of each stretch with one form, in order.
    forms: Vec<(usize, Form)>,
}

/// How carefully the marks are set.
#[derive(Clone, Copy, PartialEq)]
enum Care {
    Light,
    Escaped,
    /// Marks also keep off the punctuation they would not hold beside.
    Tight,
}

#[derive(Clone, PartialEq)]
enum Mark {
    Link(Link, bool),
    Face(Face),
}

const FACES: [Face; 3] = [Face::Bold, Face::Italic, Face::Strike];

impl Words {
    pub fn plain(text: impl Into<String>) -> Self {
        Self::formed(text, Form::default())
    }

    pub fn formed(text: impl Into<String>, form: Form) -> Self {
        let text = text.into();
        let forms = if text.is_empty() {
            vec![]
        } else {
            vec![(text.len(), form)]
        };
        Self { text, forms }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Each stretch of words with one form.
    pub fn runs(&self) -> impl Iterator<Item = (Range<usize>, &Form)> {
        let mut start = 0;
        self.forms.iter().map(move |(end, form)| {
            let run = start..*end;
            start = *end;
            (run, form)
        })
    }

    pub fn push(&mut self, more: Self) {
        let at = self.text.len();
        self.text.push_str(&more.text);
        for (end, form) in more.forms {
            match self.forms.last_mut() {
                Some(last) if last.1 == form => last.0 = at + end,
                _ => self.forms.push((at + end, form)),
            }
        }
    }

    pub fn slice(&self, range: Range<usize>) -> Self {
        let end = self
            .text
            .floor_char_boundary(range.end.min(self.text.len()));
        let start = self.text.floor_char_boundary(range.start.min(end));
        let mut out = Self::default();
        for (run, form) in self.runs() {
            let (a, b) = (run.start.max(start), run.end.min(end));
            if a < b {
                out.push(Self::formed(&self.text[a..b], form.clone()));
            }
        }
        out
    }

    pub fn replace(&mut self, range: Range<usize>, with: Self) {
        let mut out = self.slice(0..range.start);
        out.push(with);
        out.push(self.slice(range.end..self.text.len()));
        *self = out;
    }

    /// The form of the word before, the way every editor goes on.
    pub fn form_for(&self, range: &Range<usize>) -> Form {
        let at = |i: usize| self.runs().find(|(run, _)| run.contains(&i)).map(|r| r.1);
        let before = range.start.checked_sub(1).and_then(at);
        let after = at(range.end);
        let mut form = if range.is_empty() {
            before.or(after)
        } else {
            at(range.start)
        }
        .cloned()
        .unwrap_or_default();
        // A link and a piece of code end where they end.
        let inside = |same: fn(&Form, &Form) -> bool| {
            before.zip(after).is_some_and(|(a, b)| same(a, b)) || !range.is_empty()
        };
        if !inside(|a, b| a.link == b.link) {
            form.link = None;
            form.picture = false;
        }
        if !inside(|a, b| a.code == b.code) {
            form.code = false;
        }
        form
    }

    pub fn has(&self, range: &Range<usize>, face: Face) -> bool {
        let mut any = false;
        for (run, form) in self.runs() {
            let (a, b) = (run.start.max(range.start), run.end.min(range.end));
            if a < b && !self.text[a..b].trim().is_empty() {
                if !form.has(face) {
                    return false;
                }
                any = true;
            }
        }
        any
    }

    pub fn set(&mut self, range: Range<usize>, face: Face, on: bool) {
        self.change(range, |form| form.set(face, on));
    }

    pub fn set_link(&mut self, range: Range<usize>, link: Option<Link>) {
        self.change(range, |form| {
            form.link.clone_from(&link);
            form.picture = false;
        });
    }

    fn change(&mut self, range: Range<usize>, f: impl Fn(&mut Form)) {
        let mut part = self.slice(range.clone());
        for (_, form) in &mut part.forms {
            f(form);
        }
        self.replace(range, part);
    }

    /// The link around a place in the words, with everything it covers.
    pub fn link_at(&self, at: usize) -> Option<(Range<usize>, &Link)> {
        let runs: Vec<_> = self.runs().collect();
        let hit = runs
            .iter()
            .position(|(run, form)| run.contains(&at) && form.link.is_some())?;
        let same = |i: &usize| runs[*i].1.link == runs[hit].1.link;
        let first = (0..=hit).rev().take_while(same).last()?;
        let last = (hit..runs.len()).take_while(same).last()?;
        let link = runs[hit].1.link.as_ref()?;
        Some((runs[first].0.start..runs[last].0.end, link))
    }

    /// Reads the marks of one line, without what stands before its words.
    pub fn read(source: &str, name: impl Fn(&str) -> Option<String>) -> Self {
        let core = source.trim();
        let mut out = Self::plain(&source[..source.len() - source.trim_start().len()]);
        if core.is_empty() {
            return out;
        }
        // A word before keeps the line a paragraph, whatever it begins with.
        let guarded = format!("x {core}");
        let mut skip = 2;
        let mut form = Form::default();
        let mut bare = false;
        let mut empty = false;
        for event in Parser::new_ext(&guarded, Options::ENABLE_STRIKETHROUGH) {
            match event {
                Event::Start(Tag::Strong) => form.bold = true,
                Event::End(TagEnd::Strong) => form.bold = false,
                Event::Start(Tag::Emphasis) => form.italic = true,
                Event::End(TagEnd::Emphasis) => form.italic = false,
                Event::Start(Tag::Strikethrough) => form.strike = true,
                Event::End(TagEnd::Strikethrough) => form.strike = false,
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    ..
                }) => {
                    bare = matches!(link_type, LinkType::Autolink | LinkType::Email);
                    empty = true;
                    form.link = Some(Link {
                        to: dest_url.to_string(),
                        title: title.to_string(),
                        shown: None,
                    });
                }
                Event::Start(Tag::Image {
                    dest_url, title, ..
                }) => {
                    empty = true;
                    form.picture = true;
                    form.link = Some(Link {
                        to: dest_url.to_string(),
                        title: title.to_string(),
                        shown: None,
                    });
                }
                Event::End(TagEnd::Link | TagEnd::Image) => {
                    // A link without words would be lost with the next change.
                    if empty && let Some(link) = &form.link {
                        let words = if form.picture { "Picture" } else { &link.to };
                        out.push(Self::formed(words, form.clone()));
                    }
                    empty = false;
                    bare = false;
                    form.link = None;
                    form.picture = false;
                }
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    let text = text.get(skip.min(text.len())..).unwrap_or_default();
                    skip = 0;
                    empty = empty && text.is_empty();
                    let shown = form.link.as_ref().filter(|_| bare);
                    if let Some(shown) = shown.and_then(|link| name(&link.to)) {
                        let mut form = form.clone();
                        if let Some(link) = &mut form.link {
                            link.shown = Some(shown.clone());
                        }
                        out.push(Self::formed(shown, form));
                    } else {
                        out.push(Self::formed(text, form.clone()));
                    }
                }
                Event::Code(text) => {
                    empty = false;
                    let code = Form {
                        code: true,
                        ..form.clone()
                    };
                    out.push(Self::formed(text.as_ref(), code));
                }
                _ => {}
            }
        }
        out.push(Self::plain(&source[source.trim_end().len()..]));
        out
    }

    /// The line as the file keeps it. What is written always reads the same.
    pub fn write(&self) -> String {
        let bare = self.bare();
        for care in [Care::Light, Care::Escaped, Care::Tight] {
            let line = bare.marked(care);
            let read = Self::read(&line, |_| None);
            let same = if care == Care::Tight {
                read.text == bare.text
            } else {
                read.looks_like(&bare)
            };
            if same {
                return line;
            }
        }
        Self::plain(self.text.as_str()).marked(Care::Escaped)
    }

    /// Shown names give way to the addresses they stand for.
    fn bare(&self) -> Self {
        let mut out = Self::default();
        for (run, form) in self.runs() {
            let mut form = form.clone();
            let mut text = self.text[run].replace('\n', " ");
            if let Some(link) = &mut form.link
                && link.shown.take().is_some_and(|shown| shown == text)
            {
                text.clone_from(&link.to);
            }
            out.push(Self::formed(text, form));
        }
        out
    }

    /// The same words, with the same form wherever there is something to see.
    fn looks_like(&self, other: &Self) -> bool {
        let seen = |words: &Self| {
            let mut out: Vec<(usize, Form)> = vec![];
            let mut count = 0;
            for (run, form) in words.runs() {
                let n = words.text[run]
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count();
                if n == 0 {
                    continue;
                }
                count += n;
                match out.last_mut() {
                    Some(last) if last.1 == *form => last.0 = count,
                    _ => out.push((count, form.clone())),
                }
            }
            out
        };
        self.text == other.text && seen(self) == seen(other)
    }

    /// Marks don't hold beside a space, so a space takes the form both its
    /// sides share.
    fn settled(&self, care: Care) -> Vec<(String, Form)> {
        let edge = |c: char| {
            c.is_whitespace() || care == Care::Tight && !c.is_alphanumeric() && c != '\u{200d}'
        };
        let runs: Vec<_> = self.runs().collect();
        let mut out: Vec<(String, Form)> = vec![];
        let mut add = |text: &str, form: Form| {
            if text.is_empty() {
                return;
            }
            match out.last_mut() {
                Some(last) if last.1 == form => last.0.push_str(text),
                _ => out.push((text.to_owned(), form)),
            }
        };
        let none = Form::default();
        for (i, (run, form)) in runs.iter().enumerate() {
            let text = &self.text[run.clone()];
            let before = i.checked_sub(1).map_or(&none, |i| runs[i].1);
            let after = runs.get(i + 1).map_or(&none, |r| r.1);
            // Code and an address keep every character they have.
            let whole = form.code || form.link.as_ref().is_some_and(|l| l.to == text);
            let body = if whole { text } else { text.trim_matches(edge) };
            if body.is_empty() {
                add(text, form.common(before).common(after));
                continue;
            }
            let lead = body.as_ptr() as usize - text.as_ptr() as usize;
            add(&text[..lead], form.common(before));
            add(body, (*form).clone());
            add(&text[lead + body.len()..], form.common(after));
        }
        out
    }

    fn marked(&self, care: Care) -> String {
        let runs = self.settled(care);
        let mut out = String::new();
        let mut open: Vec<Mark> = vec![];
        for (i, (text, form)) in runs.iter().enumerate() {
            let address = form.link.as_ref().is_some_and(|link| {
                link.to == *text && link.title.is_empty() && !form.picture && !form.code
            }) && !joined(&runs, i);
            let wanted = |mark: &Mark, form: &Form| match mark {
                Mark::Link(link, picture) => {
                    form.link.as_ref() == Some(link) && form.picture == *picture
                }
                Mark::Face(face) => form.has(*face),
            };
            let keep = open.iter().take_while(|m| wanted(m, form)).count();
            while open.len() > keep {
                close(&mut out, open.pop());
            }
            let mut new: Vec<Mark> = FACES
                .into_iter()
                .filter(|f| form.has(*f))
                .map(Mark::Face)
                .collect();
            if let Some(link) = form.link.clone().filter(|_| !address) {
                new.push(Mark::Link(link, form.picture));
            }
            new.retain(|mark| !open.contains(mark));
            // What goes on longest is opened first.
            let lasts = |mark: &Mark| {
                let rest = runs[i..].iter();
                rest.take_while(|(_, form)| wanted(mark, form)).count()
            };
            new.sort_by_key(|mark| std::cmp::Reverse(lasts(mark)));
            for mark in new {
                match &mark {
                    Mark::Link(_, true) => out.push_str("!["),
                    Mark::Link(_, false) => out.push('['),
                    Mark::Face(face) => out.push_str(sign(*face)),
                }
                open.push(mark);
            }
            if address {
                out.push('<');
                out.push_str(text);
                out.push('>');
            } else if form.code {
                code(&mut out, text);
            } else {
                for c in text.chars() {
                    if care != Care::Light
                        && matches!(
                            c,
                            '\\' | '`' | '*' | '_' | '~' | '[' | ']' | '<' | '>' | '&' | '!'
                        )
                    {
                        out.push('\\');
                    }
                    out.push(c);
                }
            }
        }
        while !open.is_empty() {
            close(&mut out, open.pop());
        }
        out
    }

    /// Turns marks one has just typed into what they mean. Gives where the
    /// caret goes and the form that the next words have.
    pub fn settle(&mut self, at: usize) -> Option<(usize, Form)> {
        let head = self.text.get(..at)?;
        let last = head.chars().next_back()?;
        let bytes = head.as_bytes();
        let free = |range: Range<usize>| {
            let mut runs = self.runs();
            runs.all(|(run, form)| {
                run.start >= range.end || run.end <= range.start || !form.code && !form.picture
            })
        };
        let full = |text: &str| !text.is_empty() && text.trim() == text;
        let starts = |i: usize| {
            let before = head[..i].chars().next_back();
            before.is_none_or(|c| c.is_whitespace() || "([{\"'“‘„«—–-/*_~".contains(c))
        };
        let (open, close, face) = match last {
            '*' | '_' | '~' if head.len() >= 2 && bytes[at - 2] == last as u8 => {
                let mark = &head[at - 2..];
                let open = head[..at - 2].rfind(mark)?;
                let text = &head[open + 2..at - 2];
                if !full(text)
                    || text.starts_with(last)
                    || head[..open].ends_with(last)
                    || last == '_' && !starts(open)
                {
                    return None;
                }
                let face = if last == '~' {
                    Face::Strike
                } else {
                    Face::Bold
                };
                (open..open + 2, at - 2..at, face)
            }
            '*' | '_' => {
                let open = head[..at - 1].rfind(last)?;
                let text = &head[open + 1..at - 1];
                if !full(text) || !starts(open) || head[..open].ends_with(last) {
                    return None;
                }
                (open..open + 1, at - 1..at, Face::Italic)
            }
            '`' => {
                let open = head[..at - 1].rfind('`')?;
                if !full(&head[open + 1..at - 1]) || head[..open].ends_with('`') {
                    return None;
                }
                (open..open + 1, at - 1..at, Face::Code)
            }
            ')' => {
                let middle = head.rfind("](")?;
                let open = head[..middle].rfind('[')?;
                let to = &head[middle + 2..at - 1];
                if !full(&head[open + 1..middle]) || !web(to) || !free(open..at) {
                    return None;
                }
                let link = Link {
                    to: to.to_owned(),
                    ..Default::default()
                };
                let next = self.form_for(&(open..open));
                let mut words = self.slice(open + 1..middle);
                words.set_link(0..words.text.len(), Some(link));
                let end = open + words.text.len();
                self.replace(open..at, words);
                return Some((end, next));
            }
            _ => return None,
        };
        if !free(open.start..close.end) {
            return None;
        }
        let mut next = self.form_for(&(open.start..open.start));
        next.set(face, false);
        let mut words = self.slice(open.end..close.start);
        words.set(0..words.text.len(), face, true);
        let end = open.start + words.text.len();
        self.replace(open.start..close.end, words);
        Some((end, next))
    }

    /// An address one has finished typing becomes a link to it.
    pub fn settle_address(&mut self, at: usize) -> bool {
        let Some(head) = self.text.get(..at).map(str::trim_end) else {
            return false;
        };
        let end = head.len();
        let start = head
            .rfind(char::is_whitespace)
            .map_or(0, |i| self.text.ceil_char_boundary(i + 1));
        let word = &self.text[start..end];
        let plain = self
            .runs()
            .all(|(r, f)| r.start >= end || r.end <= start || f.link.is_none() && !f.code);
        if !plain || !web(word) {
            return false;
        }
        let to = word.to_owned();
        self.set_link(
            start..end,
            Some(Link {
                to,
                ..Default::default()
            }),
        );
        true
    }
}

pub fn web(to: &str) -> bool {
    (to.starts_with("https://") || to.starts_with("http://"))
        && !to.contains(|c: char| c.is_whitespace() || matches!(c, '<' | '>'))
        && zephium_core::product::valid_url(to)
}

fn joined(runs: &[(String, Form)], i: usize) -> bool {
    let same = |j: Option<usize>| {
        j.and_then(|j| runs.get(j))
            .is_some_and(|(_, form)| form.link == runs[i].1.link)
    };
    same(i.checked_sub(1)) || same(Some(i + 1))
}

fn sign(face: Face) -> &'static str {
    match face {
        Face::Bold => "**",
        Face::Italic => "*",
        Face::Strike => "~~",
        Face::Code => "`",
    }
}

fn close(out: &mut String, mark: Option<Mark>) {
    match mark {
        Some(Mark::Face(face)) => out.push_str(sign(face)),
        Some(Mark::Link(link, _)) => {
            out.push_str("](");
            if link.to.is_empty() || link.to.contains(|c: char| " ()<>\\".contains(c)) {
                out.push('<');
                for c in link.to.chars() {
                    if matches!(c, '<' | '>' | '\\') {
                        out.push('\\');
                    }
                    out.push(c);
                }
                out.push('>');
            } else {
                out.push_str(&link.to);
            }
            if !link.title.is_empty() {
                out.push_str(" \"");
                out.push_str(&link.title.replace('\\', "\\\\").replace('"', "\\\""));
                out.push('"');
            }
            out.push(')');
        }
        None => {}
    }
}

fn code(out: &mut String, text: &str) {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    // One space at each end is taken away again when both are there.
    let pad = text.starts_with('`')
        || text.ends_with('`')
        || text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty();
    let pad = if pad { " " } else { "" };
    out.push_str(&format!("{fence}{pad}{text}{pad}{fence}"));
}

/// What a line is, from what stands before its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Head(u8),
    Bullet,
    Number(u32),
    Check(bool),
    Quote,
}

/// The marks before the words of a line, and what they say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lead<'a> {
    pub mark: &'a str,
    pub kind: Kind,
    /// How deep in a list.
    pub deep: usize,
}

pub fn lead(line: &str) -> Lead<'_> {
    let text = Lead {
        mark: "",
        kind: Kind::Text,
        deep: 0,
    };
    let rest = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - rest.len()];
    if indent.is_empty() {
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
            return Lead {
                mark: &line[..=hashes],
                kind: Kind::Head(hashes as u8),
                deep: 0,
            };
        }
        let mut quoted = rest;
        while let Some(inner) = quoted.strip_prefix('>') {
            quoted = inner.strip_prefix(' ').unwrap_or(inner);
        }
        if quoted.len() < rest.len() {
            return Lead {
                mark: &line[..rest.len() - quoted.len()],
                kind: Kind::Quote,
                deep: 0,
            };
        }
    }
    let wide: usize = indent.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    let deep = wide.div_ceil(4).min(6).max(usize::from(wide >= 2));
    let item = |len: usize, kind| Lead {
        mark: &line[..indent.len() + len],
        kind,
        deep,
    };
    if rest.starts_with(['-', '*', '+']) && rest[1..].starts_with(' ') {
        return match rest.get(2..6) {
            Some("[ ] ") => item(6, Kind::Check(false)),
            Some("[x] " | "[X] ") => item(6, Kind::Check(true)),
            _ => item(2, Kind::Bullet),
        };
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if (1..=9).contains(&digits)
        && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") "))
    {
        return item(
            digits + 2,
            Kind::Number(rest[..digits].parse().unwrap_or(1)),
        );
    }
    text
}

/// Where a piece of code begins or ends.
pub fn fence(line: &str) -> bool {
    line.starts_with("```") && !line.trim_start_matches('`').contains('`')
}

/// A line that is something of its own and no words.
pub fn stands(line: &str) -> bool {
    fence(line) || line.trim_end() == "---" || line.starts_with('|')
}

/// A whole line for the file. Words that look like a mark stay words.
pub fn line(mark: &str, words: &Words) -> String {
    let body = words.write();
    let whole = format!("{mark}{body}");
    let same = |whole: &str| lead(whole).mark == mark && !(mark.is_empty() && stands(whole));
    if same(&whole) {
        return whole;
    }
    let first = body.len() - body.trim_start().len();
    let digits = body[first..].len()
        - body[first..]
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    let at = first + digits;
    let escaped = format!("{mark}{}\\{}", &body[..at], &body[at..]);
    if same(&escaped) && Words::read(&escaped[mark.len()..], |_| None).text() == words.bare().text()
    {
        escaped
    } else {
        whole
    }
}

/// The cells of a table's line, as places in it.
pub fn cells(line: &str) -> Option<Vec<Range<usize>>> {
    let end = line.trim_end().len();
    if !line.starts_with('|') || end < 2 {
        return None;
    }
    let mut out = vec![];
    let mut from = 1;
    let mut skip = false;
    for (i, c) in line[..end].char_indices().skip(1) {
        if skip {
            skip = false;
        } else if c == '\\' {
            skip = true;
        } else if c == '|' {
            out.push(from..i);
            from = i + 1;
        }
    }
    if from < end {
        out.push(from..end);
    }
    for cell in &mut out {
        let text = &line[cell.clone()];
        let start = cell.start + text.len() - text.trim_start().len();
        let trimmed = text.trim();
        // An empty cell is written in after its first space.
        *cell = if trimmed.is_empty() {
            let at = cell.start + usize::from(text.starts_with(' '));
            at..at
        } else {
            start..start + trimmed.len()
        };
    }
    Some(out)
}

/// The line under a table's head.
pub fn rule(line: &str) -> bool {
    cells(line).is_some_and(|cells| {
        cells.iter().all(|cell| {
            let text = line[cell.clone()].trim_matches(':');
            !text.is_empty() && text.bytes().all(|b| b == b'-')
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(source: &str) -> Words {
        Words::read(source, |_| None)
    }

    #[test]
    fn a_line_reads_without_marks_and_is_written_as_it_was() {
        for (source, text) in [
            ("The room is about **light**.", "The room is about light."),
            (
                "*warm white* and ~~cold~~ `x*y*`",
                "warm white and cold x*y*",
            ),
            (
                "***both*** and **bold *and italic* here**",
                "both and bold and italic here",
            ),
            (
                "See [the **big** page](https://a.b/c) now",
                "See the big page now",
            ),
            ("<https://a.b/c>", "https://a.b/c"),
            ("[Whiplash](page:12)", "Whiplash"),
            ("![Plan](image:9) under it", "Plan under it"),
            (
                "2 * 3 * 4 = 24, snake_case_name",
                "2 * 3 * 4 = 24, snake_case_name",
            ),
            ("[a](<b c> \"t\\\"x\")", "a"),
            ("  words with space  ", "  words with space  "),
            (
                "[[Other note]] and <br> stay",
                "[[Other note]] and <br> stay",
            ),
            ("zażółć **gęślą** jaźń", "zażółć gęślą jaźń"),
            ("", ""),
        ] {
            let words = read(source);
            assert_eq!(words.text(), text);
            assert_eq!(words.write(), source);
        }
    }

    /// Whatever is typed and however it is formed, the file says the same.
    #[test]
    fn nothing_typed_is_ever_lost_in_the_file() {
        let pieces = [
            "a",
            " ",
            "*",
            "**",
            "_",
            "`",
            "``",
            "~~",
            "[",
            "](",
            ")",
            "<",
            ">",
            "&amp;",
            "\\",
            "「強調」",
            "word",
            "!",
            "#",
            "- ",
            "1. ",
            "|",
            "---",
            "```",
            "https://a.b",
            "é",
            ".",
            "> ",
            "x",
            "\t",
        ];
        let marks = ["", "# ", "- ", "- [ ] ", "3. ", "> ", "    - "];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..20000 {
            let mut words = Words::default();
            for _ in 0..next(7) {
                let mut form = Form::default();
                for face in [Face::Bold, Face::Italic, Face::Strike, Face::Code] {
                    form.set(face, next(5) == 0);
                }
                if next(8) == 0 {
                    form.link = Some(Link {
                        to: ["https://a.b/(c)", "page:1", "a b"][next(3)].into(),
                        ..Default::default()
                    });
                }
                words.push(Words::formed(pieces[next(pieces.len())], form));
            }
            let mark = marks[next(marks.len())];
            let whole = line(mark, &words);
            let found = lead(&whole);
            // A mark typed after a list's own may become part of it.
            if found.mark != mark {
                assert!(!mark.is_empty(), "{whole:?} for {words:?}");
                continue;
            }
            assert_eq!(
                read(&whole[mark.len()..]).text(),
                words.text(),
                "{whole:?} for {words:?}"
            );
            assert!(!mark.is_empty() || !stands(&whole), "{whole:?}");
        }
    }

    #[test]
    fn form_survives_in_scripts_without_spaces() {
        let mut words = Words::plain("これは「強調」です");
        let range = "これは".len().."これは「強調」".len();
        words.set(range, Face::Bold, true);
        let again = read(&words.write());
        assert_eq!(again.text(), words.text());
        let inner = "これは「".len().."これは「強調".len();
        assert!(again.has(&inner, Face::Bold));
    }

    #[test]
    fn typed_marks_become_what_they_mean() {
        for (typed, text, source) in [
            ("a **b c**", "a b c", "a **b c**"),
            ("*b*", "b", "*b*"),
            ("_b_", "b", "*b*"),
            ("~~b~~", "b", "~~b~~"),
            ("`b`", "b", "`b`"),
            ("[b](https://a.b)", "b", "[b](https://a.b)"),
        ] {
            let mut words = Words::plain(typed);
            let (at, next) = words.settle(typed.len()).unwrap();
            assert_eq!(
                (words.text(), at, next),
                (text, text.len(), Form::default())
            );
            assert_eq!(words.write(), source);
        }
        for typed in [
            "2 * 3 *",
            "**",
            "****",
            "a ** b **",
            "snake_case_",
            "**x*",
            "[b](x)",
            "2*3*",
        ] {
            assert!(Words::plain(typed).settle(typed.len()).is_none(), "{typed}");
        }
    }

    #[test]
    fn words_go_on_as_the_ones_before_but_a_link_ends() {
        let words = read("**bold** [link](https://a.b) `code`");
        assert!(words.form_for(&(4..4)).bold);
        assert!(words.form_for(&(7..7)).link.is_some());
        assert!(words.form_for(&(9..9)).link.is_none());
        assert!(!words.form_for(&(14..14)).code);
        assert_eq!(words.link_at(6).unwrap().0, 5..9);
    }

    #[test]
    fn a_page_shows_its_name_and_the_file_keeps_the_address() {
        let words = Words::read("see <https://a.b/c> there", |_| Some("A page".into()));
        assert_eq!(words.text(), "see A page there");
        assert_eq!(words.write(), "see <https://a.b/c> there");
    }

    #[test]
    fn lists_quotes_and_tables_are_told_apart() {
        for (source, mark, kind, deep) in [
            ("### a", "### ", Kind::Head(3), 0),
            ("- [x] a", "- [x] ", Kind::Check(true), 0),
            ("  - a", "  - ", Kind::Bullet, 1),
            ("\t\t12. a", "\t\t12. ", Kind::Number(12), 2),
            ("> > a", "> > ", Kind::Quote, 0),
            ("-a", "", Kind::Text, 0),
            ("    code", "", Kind::Text, 0),
        ] {
            assert_eq!(lead(source), Lead { mark, kind, deep });
        }
        let row = "| a \\| b |  | c |";
        let cells = cells(row).unwrap();
        let text: Vec<_> = cells.iter().map(|c| &row[c.clone()]).collect();
        assert_eq!(text, ["a \\| b", "", "c"]);
        assert!(rule("| --- | :-: |") && !rule(row));
    }
}
