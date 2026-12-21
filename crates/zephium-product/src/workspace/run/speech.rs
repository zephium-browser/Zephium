use super::*;
use pulldown_cmark::{Event as Mark, Options, Parser, Tag, TagEnd};

pub(super) fn citations(words: &str, sources: &[Source], request: &str) -> (String, Vec<Citation>) {
    let mut ids = vec![];
    let mut out = String::new();
    let mut tail = words;
    while let Some((before, after)) = tail.split_once('[') {
        out.push_str(before);
        tail = after;
        if let Some((digits, rest)) = after.split_once(']')
            && !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            if let Ok(id) = digits.parse::<Citation>()
                && let Some(s) = sources.get(usize::from(id).wrapping_sub(1))
                && (s.page.is_some()
                    || !matches!(s.kind, CardKind::Search(_) | CardKind::Answer(_)))
                && (ids.contains(&id) || ids.len() < 16)
                && answer::unsourced_amount(
                    before.rsplit(". ").next().unwrap_or(before),
                    [s],
                    request,
                )
                .is_none()
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
                // A link and its footnote can resolve to the same page.
                let marker = format!("[{id}]");
                if !out
                    .trim_end_matches([' ', '.', ',', '!', '?'])
                    .ends_with(&marker)
                {
                    out.push_str(&marker);
                }
            }
            tail = rest;
        } else {
            out.push('[');
        }
    }
    out.push_str(tail);
    (out.trim().to_owned(), ids)
}

/// An address in prose is not a new navigation target. Only point back
/// to an actual page from this answer, never to a search snippet.
fn reference(url: &str, sources: &[Source]) -> Option<usize> {
    let url = url::Url::parse(url).ok()?;
    sources
        .iter()
        .position(|s| {
            s.page.as_ref().is_some_and(|(address, _)| {
                url::Url::parse(address).is_ok_and(|read| {
                    read.origin() == url.origin()
                        && crate::workspace::evidence::same_page(&read, &url)
                })
            })
        })
        .map(|i| i + 1)
}

// A citation number disappears in the sheet. Keep the site name when
// the address itself was the answer.
fn site(id: usize, sources: &[Source]) -> String {
    let host = sources
        .get(id.wrapping_sub(1))
        .and_then(|s| s.page.as_ref())
        .and_then(|(address, _)| url::Url::parse(address).ok())
        .and_then(|url| url.domain().map(str::to_owned))
        .unwrap_or_default();
    format!("{host} [{id}]")
}

fn bare(words: &str, sources: &[Source]) -> String {
    let mut out = String::new();
    for word in words.split_inclusive(char::is_whitespace) {
        let Some(at) = word.to_ascii_lowercase().find("http").filter(|i| {
            word[*i..].get(..7).is_some_and(|s| {
                s.eq_ignore_ascii_case("http://") || s.eq_ignore_ascii_case("https:/")
            })
        }) else {
            out.push_str(word);
            continue;
        };
        out.push_str(&word[..at]);
        let address =
            word[at..].trim_end_matches(|c: char| c.is_whitespace() || ".,;:)]>".contains(c));
        if let Some(id) = reference(address, sources) {
            out.push_str(&site(id, sources))
        }
        out.push_str(&word[at + address.len()..]);
    }
    out
}

fn split(text: &str, limit: usize) -> Vec<String> {
    let mut rest = text.trim();
    let mut parts = vec![];
    while rest.len() > limit {
        let prefix = &rest[..rest.floor_char_boundary(limit)];
        let at = prefix
            .rfind(char::is_whitespace)
            .filter(|n| *n > 0)
            .unwrap_or(prefix.len());
        parts.push(rest[..at].to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest.to_owned())
    }
    parts
}

#[derive(Default)]
struct Writing {
    parts: Vec<Part>,
    title: String,
    text: String,
    items: Vec<Fact>,
    cells: Vec<String>,
    columns: Vec<String>,
    rows: Vec<Vec<Cell>>,
}

impl Writing {
    fn paragraph(&mut self, sources: &[Source], request: &str, item: bool) {
        let line = bare(&std::mem::take(&mut self.text), sources);
        for words in split(&line, if item { 2048 } else { 4096 }) {
            let (text, ids) = citations(&words, sources, request);
            if text.is_empty() {
                continue;
            }
            if item {
                self.items.push(Fact {
                    text,
                    source: ids.first().copied().unwrap_or(0),
                });
            } else {
                self.parts.push(Part::Text {
                    title: std::mem::take(&mut self.title),
                    text,
                    sources: ids,
                    cases: vec![],
                    values: vec![],
                });
            }
        }
    }

    fn table_row(&mut self) {
        // Stored cells are short. Continue a long row on the next line
        // without dropping the rest of the comparison or clipping a word.
        let cells = self
            .cells
            .drain(..)
            .map(|c| split(&c, 64))
            .collect::<Vec<_>>();
        let count = cells.iter().map(Vec::len).max().unwrap_or_default();
        for n in 0..count {
            self.rows.push(
                cells
                    .iter()
                    .map(|c| Cell::Label(c.get(n).cloned().unwrap_or_else(|| "—".into())))
                    .collect(),
            );
        }
    }
}

// A vertical bar in inline code is data even inside a Markdown table.
// Let the parser locate code spans so fenced examples are left alone.
fn protect_cells(words: &str) -> std::borrow::Cow<'_, str> {
    if !words.contains('|') || !words.contains('`') {
        return words.into();
    }
    let mut out = String::new();
    let mut start = 0;
    for (event, span) in Parser::new(words).into_offset_iter() {
        if let Mark::Code(code) = event
            && code.contains('|')
            && words[..span.start]
                .rsplit_once('\n')
                .map_or(&words[..span.start], |(_, line)| line)
                .trim_start()
                .starts_with('|')
        {
            for (at, _) in words[span.clone()].match_indices('|') {
                let pos = span.start + at;
                if !words[..pos].ends_with('\\') {
                    out.push_str(&words[start..pos]);
                    out.push('\\');
                    start = pos;
                }
            }
        }
    }
    if start == 0 {
        return words.into();
    }
    out.push_str(&words[start..]);
    out.into()
}

/// Both checked speech and the fallback draft follow the same path.
/// The parser supplies structure only. HTML and image loads have no authority.
fn parts(words: &str, sources: &[Source], request: &str) -> Vec<Part> {
    let mut w = Writing::default();
    let mut list = 0usize;
    let words = protect_cells(words);
    for event in writing(&words, sources) {
        match event {
            Mark::Text(t) => w.text.push_str(&t),
            Mark::Start(Tag::List(_)) => {
                if list > 0 {
                    w.paragraph(sources, request, true);
                }
                list += 1;
            }
            Mark::End(TagEnd::Item) => w.paragraph(sources, request, true),
            Mark::End(TagEnd::List(_)) => {
                list = list.saturating_sub(1);
                if list == 0 {
                    for items in w.items.chunks(64) {
                        w.parts.push(Part::Plan {
                            title: std::mem::take(&mut w.title),
                            days: false,
                            tasks: false,
                            items: items.to_vec(),
                        })
                    }
                    w.items.clear();
                }
            }
            Mark::End(TagEnd::Heading(_)) => {
                if !w.title.is_empty() || w.text.len() > 80 {
                    w.paragraph(sources, request, false);
                } else {
                    let heading = bare(&std::mem::take(&mut w.text), sources);
                    w.title = citations(&heading, sources, request).0;
                }
            }
            Mark::End(TagEnd::Paragraph | TagEnd::CodeBlock) => {
                w.paragraph(sources, request, list > 0)
            }
            Mark::End(TagEnd::TableCell) => {
                let text = bare(&std::mem::take(&mut w.text), sources);
                w.cells.push(citations(&text, sources, request).0);
            }
            Mark::End(TagEnd::TableHead) => w.columns = std::mem::take(&mut w.cells),
            Mark::End(TagEnd::TableRow) => w.table_row(),
            Mark::End(TagEnd::Table) => {
                if w.columns.len() <= 12
                    && w.columns.iter().all(|c| c.len() <= 64)
                    && !w.rows.is_empty()
                {
                    for rows in w.rows.chunks(64) {
                        w.parts.push(Part::Table {
                            title: std::mem::take(&mut w.title),
                            columns: w.columns.clone(),
                            rows: rows.to_vec(),
                            units: vec![],
                            pick: None,
                        });
                    }
                } else {
                    w.text = w.columns.join(" · ");
                    w.paragraph(sources, request, false);
                    for row in std::mem::take(&mut w.rows) {
                        w.text = row
                            .into_iter()
                            .filter_map(|c| {
                                if let Cell::Label(s) = c {
                                    Some(s)
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" · ");
                        w.paragraph(sources, request, false);
                    }
                }
                w.rows.clear();
                w.columns.clear();
            }
            _ => {}
        }
        if w.parts.len() >= 64 {
            break;
        }
    }
    if w.text.is_empty() {
        w.text = std::mem::take(&mut w.title);
    }
    w.paragraph(sources, request, false);
    w.parts
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    pub(super) async fn speak(&mut self, text: &str) -> Result<()> {
        if !safe(text, 32768) {
            return Ok(());
        }
        for part in parts(text, &self.state.sources, &self.state.request.words) {
            if self.answer().blocks().len() >= 64 {
                break;
            }
            if self.answer().blocks().iter().any(|b| {
                b.part == part
                    || matches!((&b.part, &part),
                    (Part::MessageDraft { body, .. }, Part::Text { title, text, sources, .. })
                        if title.is_empty() && sources.is_empty() && text.trim() == body.trim())
            }) {
                continue;
            }
            let id = (100..=u16::MAX)
                .find(|n| !self.answer().blocks().iter().any(|b| b.id == *n))
                .ok_or(Error::Capacity)?;
            let mut answer = self.answer().clone();
            answer.put(Block { id, part })?;
            let values = match answer.render(&self.state.sources, &self.state.request.words) {
                Ok(values) => values,
                Err(Error::Invalid | Error::Capacity) if self.has_answer() => continue,
                Err(e) => return Err(e),
            };
            if !self.written {
                self.written = true;
                self.log(Activity::Writing);
            }
            self.show_answer(answer, values, id).await?;
        }
        Ok(())
    }
}

pub(super) fn preview(text: &str) -> Option<&str> {
    let end = text
        .find([
            '*', '_', '[', ']', '<', '>', '|', '#', '~', '@', '`', '\n', ':',
        ])
        .unwrap_or(text.len());
    let prefix = &text[..end];
    let stable = prefix.rsplit_once(char::is_whitespace)?.0.trim();
    (!stable.is_empty()
        && !stable.starts_with(['-', '+', '•'])
        && !stable.starts_with(|c: char| c.is_ascii_digit()))
    .then_some(stable)
}

fn writing<'a>(words: &'a str, sources: &'a [Source]) -> impl Iterator<Item = Mark<'a>> {
    let mut link = None;
    let mut autolink = false;
    Parser::new_ext(
        words,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
    )
    .filter_map(move |event| match event {
        Mark::Start(Tag::Link {
            dest_url,
            link_type,
            ..
        }) => {
            link = reference(&dest_url, sources);
            autolink = matches!(link_type, pulldown_cmark::LinkType::Autolink);
            None
        }
        Mark::End(TagEnd::Link) => {
            let bare = std::mem::take(&mut autolink);
            link.take().map(|id| {
                let text = if bare {
                    site(id, sources)
                } else {
                    format!(" [{id}]")
                };
                Mark::Text(text.into())
            })
        }
        Mark::Text(t) | Mark::Code(t) => (!autolink).then_some(Mark::Text(t)),
        Mark::SoftBreak | Mark::HardBreak => Some(Mark::Text(" ".into())),
        other => Some(other),
    })
}

pub(super) fn inline(words: &str, sources: &[Source]) -> String {
    let mut text = String::new();
    for e in writing(words, sources) {
        match e {
            Mark::Text(t) => text.push_str(&t),
            Mark::End(
                TagEnd::Paragraph | TagEnd::TableCell | TagEnd::Item | TagEnd::Heading(_),
            ) => text.push(' '),
            _ => {}
        }
    }
    bare(text.trim(), sources)
}
