//! What a coding agent says, read from its Markdown into the same sections an
//! answer is made of. Its words are shown and never followed: pictures and raw
//! markup in them stay words.

use std::sync::Arc;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::workspace::{spoken, Row, Section, Span, Style, Words};

/// More of one message than this is not laid out.
const SECTIONS: usize = 400;

#[derive(Default)]
struct Reader {
    out: Vec<Section>,
    line: Words,
    strong: u8,
    soft: u8,
    link: Option<(String, String)>,
    /// The lists that are open: numbered or not, and their lines so far.
    lists: Vec<Style>,
    items: Vec<Words>,
    code: Option<(String, String)>,
    quote: Option<String>,
    head: Option<Vec<String>>,
    rows: Vec<Row>,
    cells: Vec<Words>,
}

/// One message, read while it comes in. A paragraph that another one follows
/// can no longer change, so only what is after it is read again.
#[derive(Default)]
pub struct Reading {
    parts: Vec<Arc<Section>>,
    /// So many of the parts stand for good, and so far into the words.
    stands: usize,
    at: usize,
    /// How long the words were, and whether they were all there.
    until: Option<(usize, bool)>,
}

impl Reading {
    /// The words went on. They begin as they did, or `Reading` begins anew.
    pub fn read(&mut self, words: &str, whole: bool) -> &[Arc<Section>] {
        if self.until == Some((words.len(), whole)) {
            return &self.parts;
        }
        if !words.is_char_boundary(self.at) || self.parts.len() >= SECTIONS {
            *self = Self::default();
        }
        let rest = &words[self.at..];
        // A line that is not all there may still belong to what is above it.
        let lines = rest.rfind('\n').map_or(0, |n| n + 1);
        let settled = last_block(&rest[..lines]);
        self.parts.truncate(self.stands);
        if settled > 0 {
            let parts = read(&rest[..settled]).into_iter().map(Arc::new);
            self.parts.extend(parts);
            (self.stands, self.at) = (self.parts.len(), self.at + settled);
        }
        let open = &words[self.at..];
        let open = if whole { read(open) } else { read_begun(open) };
        self.parts.extend(open.into_iter().map(Arc::new));
        self.parts.truncate(SECTIONS);
        self.until = Some((words.len(), whole));
        &self.parts
    }

    pub fn parts(&self) -> &[Arc<Section>] {
        &self.parts
    }
}

/// Where the last block of these words begins. Everything above it is over.
fn last_block(words: &str) -> usize {
    let (mut deep, mut last) = (0_usize, 0);
    for (event, place) in Parser::new_ext(words, options()).into_offset_iter() {
        match event {
            Event::Start(_) => {
                if deep == 0 {
                    last = place.start;
                }
                deep += 1;
            }
            Event::End(_) => deep = deep.saturating_sub(1),
            _ if deep == 0 => last = place.start,
            _ => {}
        }
    }
    // The line it begins on belongs to it from its first letter.
    words[..last].rfind('\n').map_or(0, |n| n + 1)
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH
}

/// Reads a message that is still written. What has only begun, as the first
/// line of a table or a word's emphasis, never stands there as signs.
pub fn read_begun(markdown: &str) -> Vec<Section> {
    read(&begun(markdown))
}

fn begun(markdown: &str) -> String {
    let at = markdown.rfind('\n').map_or(0, |n| n + 1);
    let (before, last) = markdown.split_at(at);
    let fences = before.lines().filter(|l| l.trim_start().starts_with("```"));
    if fences.count() % 2 == 1 {
        let ends = last.trim_start().starts_with('`') && last.trim().chars().all(|c| c == '`');
        return if ends { before } else { markdown }.into();
    }
    // A row is shown once it is whole, a table once its second line is there.
    if last.is_empty() || last.trim_start().starts_with('|') {
        let row = |l: &&str| l.trim_start().starts_with('|');
        let table = before.split_inclusive('\n').rev().take_while(row);
        let (rows, long) = table.fold((0, 0), |(n, long), l| (n + 1, long + l.len()));
        let kept = if rows == 1 { long } else { 0 };
        return before[..before.len() - kept].into();
    }
    if last.trim_start().starts_with("```") {
        return before.into();
    }
    let lone = |c: char| "#*-_`~>+=".contains(c) || c.is_whitespace();
    if last.chars().all(lone) {
        return before.into();
    }
    let mut last = last.trim_end_matches(['*', '`', '[']).to_owned();
    if let Some(open) = last.rfind('[')
        && !last[open..].contains(')')
    {
        last.truncate(open);
    }
    for sign in ["`", "**"] {
        if last.matches(sign).count() % 2 == 1 {
            last.truncate(last.trim_end().len());
            last.push_str(sign);
        }
    }
    format!("{before}{last}")
}

/// Reads one message. It may end in the middle.
pub fn read(markdown: &str) -> Vec<Section> {
    let mut reader = Reader::default();
    for event in Parser::new_ext(markdown, options()) {
        reader.take(event);
        if reader.out.len() >= SECTIONS {
            break;
        }
    }
    reader.out
}

impl Reader {
    fn say(&mut self, words: &str) {
        if let Some((_, text)) = &mut self.code {
            text.push_str(words);
            return;
        }
        if let Some((name, _)) = &mut self.link {
            name.push_str(words);
            return;
        }
        let same = match (self.line.last_mut(), self.strong > 0, self.soft > 0) {
            (Some(Span::Strong(last)), true, _)
            | (Some(Span::Soft(last)), false, true)
            | (Some(Span::Plain(last)), false, false) => Some(last),
            _ => None,
        };
        if let Some(last) = same {
            return last.push_str(words);
        }
        self.line.push(match (self.strong > 0, self.soft > 0) {
            (true, _) => Span::Strong(words.into()),
            (_, true) => Span::Soft(words.into()),
            _ => Span::Plain(words.into()),
        });
    }

    fn put(&mut self, section: Section) {
        self.out.push(section);
    }

    /// The line that was read, as what it stands in needs it.
    fn end_line(&mut self) {
        let words = std::mem::take(&mut self.line);
        if words.is_empty() {
            return;
        }
        if let Some(quote) = &mut self.quote {
            if !quote.is_empty() {
                quote.push('\n');
            }
            quote.push_str(&spoken(&words));
        } else if self.lists.is_empty() {
            self.put(Section::Text { words });
        } else {
            self.items.push(words);
        }
    }

    fn end_list(&mut self, style: Style) {
        let items = std::mem::take(&mut self.items);
        if !items.is_empty() {
            self.put(Section::List { style, items });
        }
    }

    fn take(&mut self, event: Event) {
        match event {
            Event::Text(words) | Event::Html(words) | Event::InlineHtml(words) => self.say(&words),
            Event::SoftBreak | Event::HardBreak => self.say(" "),
            Event::Code(words) => match &mut self.link {
                Some((name, _)) => name.push_str(&words),
                None => self.line.push(Span::Code(words.into_string())),
            },
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Strong => self.strong += 1,
            Tag::Emphasis => self.soft += 1,
            Tag::Link { dest_url, .. } => {
                self.link = Some((String::new(), dest_url.into_string()));
            }
            Tag::List(first) => {
                // A list in a list goes on under the line it belongs to.
                self.end_line();
                if let Some(outer) = self.lists.last().copied()
                    && self.lists.len() == 1
                    && outer == Style::Steps
                    && first.is_none()
                {
                    self.lists.push(outer);
                    return;
                }
                self.lists.push(match first {
                    Some(_) => Style::Steps,
                    None => Style::Points,
                });
            }
            Tag::CodeBlock(kind) => {
                self.end_line();
                if let Some(style) = self.lists.first().copied() {
                    self.end_list(style);
                }
                let language = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([' ', ',', ':']).next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::BlockQuote(_) => self.quote = Some(String::new()),
            Tag::Table(_) => (self.head, self.rows) = (None, vec![]),
            Tag::TableHead | Tag::TableRow => self.cells.clear(),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Heading(_) => {
                let text = spoken(&std::mem::take(&mut self.line));
                if !text.trim().is_empty() {
                    self.put(Section::Heading { text });
                }
            }
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Emphasis => self.soft = self.soft.saturating_sub(1),
            TagEnd::Link => {
                if let Some((words, url)) = self.link.take()
                    && !words.is_empty()
                {
                    self.line.push(Span::Link { words, url });
                }
            }
            TagEnd::Paragraph | TagEnd::Item => self.end_line(),
            TagEnd::List(_) => {
                self.end_line();
                let style = self.lists.pop().unwrap_or(Style::Points);
                if self.lists.is_empty() {
                    self.end_list(style);
                }
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut text)) = self.code.take() {
                    text.truncate(text.trim_end().len());
                    self.put(Section::Code { language, text });
                }
            }
            TagEnd::BlockQuote(_) => {
                if let Some(text) = self.quote.take().filter(|t| !t.is_empty()) {
                    self.put(Section::Quote { text, source: 0 });
                }
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.line);
                self.cells.push(cell);
            }
            TagEnd::TableHead => {
                let cells = std::mem::take(&mut self.cells);
                let named = cells.iter().map(|c| spoken(c));
                self.head = Some(named.collect());
            }
            TagEnd::TableRow => {
                let cells = std::mem::take(&mut self.cells);
                self.rows.push(Row {
                    cells,
                    source: 0,
                    picked: false,
                });
            }
            TagEnd::Table => {
                if let Some(columns) = self.head.take() {
                    let rows = std::mem::take(&mut self.rows);
                    self.put(Section::Grid {
                        columns,
                        rows,
                        pick: None,
                        heads: vec![],
                        told: None,
                        named: false,
                        measures: vec![],
                    });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_ends_in_the_middle_is_still_read() {
        let whole = "Both are **done**.\n\n1. Form\n   - keeps seats\n2. Mail\n\n```rust\nfn a() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        for end in (0..=whole.len()).filter(|n| whole.is_char_boundary(*n)) {
            read(&whole[..end]);
        }
        let parts = read(whole);
        assert!(
            matches!(&parts[1], Section::List { style: Style::Steps, items } if items.len() == 3)
        );
        assert!(
            matches!(&parts[2], Section::Code { language, text } if language == "rust" && text == "fn a() {}")
        );
        assert!(matches!(&parts[3], Section::Grid { rows, .. } if rows.len() == 1));
    }

    #[test]
    fn a_message_that_is_still_written_shows_no_signs() {
        let whole = "It is **done** in `list.ts`, see [the page](https://example.org/a).\n\n| Entry | Saved |\n|---|---|\n| **One** | today |\n\n## Next\n\n- the archive\n\n```sh\nls\n```\n";
        for end in (0..=whole.len()).filter(|n| whole.is_char_boundary(*n)) {
            let shown = format!("{:?}", read_begun(&whole[..end]));
            for sign in ["|", "**", "`", "](", "##", "--"] {
                assert!(!shown.contains(sign), "{sign} in {shown}");
            }
        }
        assert_eq!(
            format!("{:?}", read_begun(whole)),
            format!("{:?}", read(whole))
        );
        let code = "```sh\na | b `c` **";
        assert!(format!("{:?}", read_begun(code)).contains("a | b `c` **"));
    }

    #[test]
    fn a_message_read_as_it_comes_is_the_one_read_at_once() {
        let whole = "It is **done**, see [the page](https://example.org/a).\n\n1. Form\n   - keeps seats\n\n2. Mail\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nTitle\n---\n\n> said\n\n- one\n\n  ```rust\n  fn a() {}\n\n  ```\n- two\n\n```sh\nls\n\n# no title\n```\n***\nThe end – really.\n";
        for by in [1, 7, 40] {
            let mut reading = Reading::default();
            let ends = (0..=whole.len()).filter(|n| whole.is_char_boundary(*n));
            for end in ends.step_by(by) {
                let so_far = &whole[..end];
                let read = format!("{:?}", reading.read(so_far, false));
                assert_eq!(read, format!("{:?}", read_begun(so_far)), "{so_far}");
            }
            let read = format!("{:?}", reading.read(whole, true));
            assert_eq!(read, format!("{:?}", super::read(whole)));
        }
    }

    #[test]
    fn markup_and_pictures_stay_words() {
        let parts = read("<script>x</script> ![a](https://example.org/p.png)");
        assert!(parts
            .iter()
            .all(|p| matches!(p, Section::Text { .. } | Section::Heading { .. })));
    }
}
