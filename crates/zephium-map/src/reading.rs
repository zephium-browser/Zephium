use crate::{
    destinations::target_key,
    doc::{Landmark, Marks, Role, Style},
    glance::{self, Date},
    Doc, Node,
};
use url::Url;

pub const MAX_BLOCKS: usize = 240;
pub const MAX_TEXT_BYTES: usize = 96 * 1024;
pub const MAX_LINKS: usize = 400;
pub const MAX_IMAGES: usize = 12;

pub struct Reading {
    pub title: String,
    pub site: String,
    pub byline: Option<String>,
    pub published: Option<Date>,
    pub minutes: u16,
    pub lead_picture: Option<u16>,
    pub blocks: Vec<Block>,
    pub truncated: bool,
    links: Vec<Url>,
    images: Vec<Url>,
}
impl Reading {
    pub fn take_targets(&mut self) -> (Vec<Url>, Vec<Url>) {
        (
            std::mem::take(&mut self.links),
            std::mem::take(&mut self.images),
        )
    }

    pub fn link(&self, index: u16) -> Option<&Url> {
        self.links.get(usize::from(index))
    }
    pub fn image(&self, index: u16) -> Option<&Url> {
        self.images.get(usize::from(index))
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(Vec<Run>),
    List {
        ordered: bool,
        items: Vec<Vec<Run>>,
    },
    Quote(Vec<Run>),
    Code {
        text: String,
        language: Option<String>,
    },
    Image {
        index: u16,
        alt: Option<String>,
        caption: Option<String>,
        ratio_milli: Option<u16>,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
    pub link: Option<u16>,
}

#[derive(Clone, Copy, Default)]
struct Weight {
    prose: usize,
    total: usize,
    chars: usize,
}

pub(crate) fn boilerplate(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let promo = lower.len() <= 240
        && [
            "black friday savings",
            "save $",
            "save up to ",
            "sign up for our newsletter",
            "subscribe to our newsletter",
            "limited time offer",
            "free shipping on ",
        ]
        .iter()
        .any(|s| lower.starts_with(s));
    promo
        || crate::results::CONSENT.iter().any(|&phrase| match phrase {
            "cookie" | "consent" => lower.trim() == phrase,
            _ => lower.contains(phrase),
        })
        || [
            "cookie settings",
            "cookie preferences",
            "manage cookies",
            "manage your consent",
        ]
        .iter()
        .any(|phrase| lower.contains(phrase))
        || crate::results::CHALLENGE
            .iter()
            .any(|word| lower.contains(word))
}

pub(crate) struct Content {
    keep: Vec<bool>,
    pub chars: usize,
}
impl Content {
    pub fn new(doc: &Doc) -> Self {
        let nodes = doc.nodes();
        let mut keep = Vec::with_capacity(nodes.len());
        let mut weights = vec![Weight::default(); nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            let excluded = n.hidden
                || n.marks.has(Marks::SPONSORED)
                || n.marks.has(Marks::GENERATED)
                || matches!(
                    n.role,
                    Role::Dialog
                        | Role::FrameBoundary
                        | Role::Landmark {
                            landmark: Some(
                                Landmark::Navigation
                                    | Landmark::Banner
                                    | Landmark::Contentinfo
                                    | Landmark::Complementary
                                    | Landmark::Form
                                    | Landmark::Search
                            )
                        }
                );
            let allowed = n
                .parent_index()
                .is_none_or(|p| keep[p] && !nodes[p].marks.has(Marks::BYLINE))
                && !excluded
                && !boilerplate(&n.text);
            keep.push(allowed);
            if !allowed || n.marks.has(Marks::BYLINE) {
                continue;
            }
            let len = n.text.chars().count();
            let prose = matches!(
                n.role,
                Role::Paragraph | Role::Document | Role::ListItem | Role::CodeBlock | Role::Cell
            );
            let counted = prose
                || matches!(n.role, Role::Heading { .. } | Role::Text)
                    && !crate::ancestors(nodes, i).skip(1).any(|p| {
                        matches!(
                            nodes[p].role,
                            Role::Paragraph
                                | Role::ListItem
                                | Role::CodeBlock
                                | Role::Heading { .. }
                        )
                    });
            // List items and table cells already hold the text of their inline paragraphs.
            let repeated = counted
                && !matches!(
                    n.role,
                    Role::ListItem | Role::Table | Role::Cell | Role::CellHeader | Role::CodeBlock
                )
                && crate::ancestors(nodes, i)
                    .skip(1)
                    .map(|p| nodes[p].role)
                    .find(|role| {
                        matches!(
                            role,
                            Role::ListItem
                                | Role::Table
                                | Role::Cell
                                | Role::CellHeader
                                | Role::CodeBlock
                        )
                    })
                    .is_some_and(|role| {
                        matches!(role, Role::ListItem | Role::Cell | Role::CellHeader)
                    });
            let counted = counted && !repeated;
            weights[i] = Weight {
                total: if n.role == Role::Link {
                    len * 3
                } else if counted {
                    len
                } else {
                    0
                },
                prose: if prose && counted { len } else { 0 },
                chars: if counted { len } else { 0 },
            };
        }
        for i in (0..nodes.len()).rev() {
            if let Some(p) = nodes[i].parent_index() {
                let child = weights[i];
                weights[p].total += child.total;
                weights[p].prose += child.prose;
                weights[p].chars += child.chars;
            }
        }
        let main = |n: &Node| {
            n.role
                == Role::Landmark {
                    landmark: Some(Landmark::Main),
                }
        };
        let root = nodes
            .iter()
            .enumerate()
            .filter(|(i, n)| {
                keep[*i]
                    && (main(n)
                        || matches!(n.role, Role::Group | Role::Document | Role::Landmark { .. }))
            })
            .max_by_key(|(i, n)| {
                let w = weights[*i];
                (
                    main(n),
                    w.chars >= 600,
                    w.prose * 1024 / w.total.max(1),
                    w.chars,
                    std::cmp::Reverse(*i),
                )
            })
            .map(|(i, _)| i);
        let chars = if let Some(i) = root {
            for (at, flag) in keep.iter_mut().enumerate() {
                *flag &= at >= i && crate::ancestors(nodes, at).any(|p| p == i);
            }
            weights[i].chars
        } else {
            weights
                .iter()
                .zip(nodes)
                .filter(|(_, n)| n.parent.is_none())
                .map(|(w, _)| w.chars)
                .sum()
        };
        Self { keep, chars }
    }
    pub fn iter<'a>(&'a self, doc: &'a Doc) -> impl Iterator<Item = (usize, &'a Node)> {
        doc.nodes()
            .iter()
            .enumerate()
            .filter(|(i, _)| self.keep[*i])
    }
}

struct Builder<'a> {
    doc: &'a Doc,
    content: Content,
    remaining: usize,
    words: usize,
    reading: Reading,
}
impl Builder<'_> {
    fn text(&mut self, raw: &str, cap: usize, verbatim: bool) -> Option<String> {
        let limit = cap.min(self.remaining);
        if raw.len() > limit {
            self.reading.truncated = true;
        }
        let value = if verbatim {
            let bounded = &raw[..raw.floor_char_boundary(limit)];
            if bounded.is_empty()
                || (!bounded.chars().all(char::is_whitespace)
                    && crate::shown(bounded, limit).is_none())
            {
                return None;
            }
            bounded
                .chars()
                .filter(|&c| crate::visible_char(c) && (!c.is_control() || c.is_ascii_whitespace()))
                .collect()
        } else {
            crate::shown(raw, limit)?
        };
        self.remaining -= value.len();
        self.words += value.split_whitespace().count();
        Some(value)
    }

    fn index(&mut self, url: &Url, image: bool) -> Option<u16> {
        target_key(url)?;
        let (list, limit) = if image {
            (&mut self.reading.images, MAX_IMAGES)
        } else {
            (&mut self.reading.links, MAX_LINKS)
        };
        if let Some(i) = list.iter().position(|u| u == url) {
            return Some(i as u16);
        }
        if list.len() >= limit {
            self.reading.truncated = true;
            return None;
        }
        let index = list.len() as u16;
        list.push(url.clone());
        Some(index)
    }

    fn runs(&mut self, i: usize) -> Vec<Run> {
        let raw = &self.doc.nodes()[i].text;
        if crate::shown(raw, raw.len()).is_none() {
            return Vec::new();
        }
        let mut runs = Vec::new();
        let mut start = 0;
        let spans = self
            .doc
            .spans
            .get(&i)
            .into_iter()
            .flatten()
            .copied()
            .chain(std::iter::once((raw.len(), Style::default())));
        for (end, style) in spans {
            let Some(value) = raw.get(start..end) else {
                break;
            };
            start = end;
            if value.is_empty() {
                continue;
            }
            let Some(text) = self.text(value, self.remaining, true) else {
                continue;
            };
            let link = style
                .link
                .and_then(|p| self.doc.nodes()[p].destination.as_ref())
                .and_then(|url| self.index(url, false));
            runs.push(Run {
                text,
                strong: style.strong,
                emphasis: style.emphasis,
                code: style.code,
                link,
            });
        }
        runs
    }

    fn block(&mut self, i: usize, end: usize) -> Option<Block> {
        let nodes = self.doc.nodes();
        let n = &nodes[i];
        Some(match n.role {
            Role::Heading { level } => Block::Heading {
                level: level.unwrap_or(2).clamp(2, 4),
                text: self.text(&n.text, self.remaining, false)?,
            },
            Role::CodeBlock => Block::Code {
                text: self.text(&n.text, 8192, true)?,
                language: n.language.clone(),
            },
            Role::Paragraph | Role::Document | Role::Text | Role::ListItem => {
                let runs = self.runs(i);
                if runs.is_empty() {
                    return None;
                }
                if n.marks.has(Marks::QUOTE) {
                    Block::Quote(runs)
                } else {
                    Block::Paragraph(runs)
                }
            }
            Role::List => {
                let mut items = Vec::new();
                for (j, node) in nodes.iter().enumerate().take(end).skip(i + 1) {
                    if self.content.keep[j] && node.role == Role::ListItem && self.remaining > 0 {
                        let runs = self.runs(j);
                        if !runs.is_empty() {
                            items.push(runs);
                        }
                    }
                }
                if items.is_empty() {
                    return None;
                }
                Block::List {
                    ordered: n.marks.has(Marks::ORDERED),
                    items,
                }
            }
            Role::Table => {
                let mut rows = Vec::new();
                let mut header = Vec::new();
                let mut cells = Vec::new();
                let mut heading = false;
                for (j, node) in nodes.iter().enumerate().take(end).skip(i + 1) {
                    if !self.content.keep[j] {
                        continue;
                    }
                    if node.role == Role::Row && !cells.is_empty() {
                        if heading && rows.is_empty() && header.is_empty() {
                            header = std::mem::take(&mut cells);
                        } else {
                            rows.push(std::mem::take(&mut cells));
                        }
                        heading = false;
                    }
                    if matches!(node.role, Role::Cell | Role::CellHeader) {
                        if rows.len() >= 24 {
                            self.reading.truncated = true;
                            break;
                        }
                        if cells.len() >= 8 {
                            self.reading.truncated = true;
                            continue;
                        }
                        heading |= node.role == Role::CellHeader;
                        cells.push(self.text(&node.text, 120, false).unwrap_or_default());
                    }
                }
                if !cells.is_empty() {
                    if heading && rows.is_empty() && header.is_empty() {
                        header = cells;
                    } else {
                        rows.push(cells);
                    }
                }
                if rows.is_empty() && header.is_empty() {
                    return None;
                }
                Block::Table { header, rows }
            }
            Role::Image => {
                let index = self.index(n.image_source.as_ref()?, true)?;
                let caption = nodes
                    .get(i + 1)
                    .filter(|next| next.parent == n.parent && next.marks.has(Marks::CAPTION))
                    .and_then(|_| nodes.get(i + 2))
                    .filter(|child| child.parent_index() == Some(i + 1) && self.content.keep[i + 2])
                    .and_then(|child| self.text(&child.text, 300, false));
                Block::Image {
                    index,
                    alt: self.text(&n.name, 300, false),
                    caption,
                    ratio_milli: self.doc.image_ratios.get(&i).copied(),
                }
            }
            _ if n.marks.has(Marks::RULE) => Block::Rule,
            _ => return None,
        })
    }
}

pub fn reading(doc: &Doc) -> Option<Reading> {
    reading_with_glance(doc).and_then(|(reading, _)| reading)
}

pub fn reading_with_glance(doc: &Doc) -> Option<(Option<Reading>, glance::Glance)> {
    reading_at_least(doc, 600)
}

/// Work can cite short static documents that do not need a full reading view.
pub fn work_reading(doc: &Doc) -> Option<Reading> {
    reading_at_least(doc, 1).and_then(|(reading, _)| reading)
}

fn reading_at_least(doc: &Doc, minimum: usize) -> Option<(Option<Reading>, glance::Glance)> {
    if crate::site::access_wall(doc).is_some() {
        return None;
    }
    let content = Content::new(doc);
    let meta = glance::from_content(doc, glance::unix_now(), &content);
    let article = if content.chars >= minimum {
        article(doc, content, &meta)
    } else {
        None
    };
    Some((article, meta))
}

fn article(doc: &Doc, content: Content, meta: &glance::Glance) -> Option<Reading> {
    let site = meta
        .site
        .clone()
        .or_else(|| crate::site::display_hostname(doc.page()).map(str::to_owned))?;
    let byline = meta.author.clone().or_else(|| {
        content
            .iter(doc)
            .filter(|(_, node)| node.marks.has(Marks::BYLINE))
            .find_map(|(_, node)| {
                let text = node.text.as_str();
                let name = text
                    .strip_prefix("By ")
                    .or_else(|| text.strip_prefix("by "))
                    .unwrap_or(text);
                if name.len() > 80 || name.eq_ignore_ascii_case("by") {
                    return None;
                }
                crate::shown(name, 80)
            })
    });
    let mut builder = Builder {
        doc,
        content,
        remaining: MAX_TEXT_BYTES,
        words: 0,
        reading: Reading {
            title: meta.title.clone().unwrap_or_else(|| site.clone()),
            site,
            byline,
            published: meta.published.clone(),
            minutes: 0,
            lead_picture: None,
            blocks: Vec::new(),
            truncated: doc.truncated(),
            links: Vec::new(),
            images: Vec::new(),
        },
    };
    builder.reading.lead_picture = meta.picture.clone().and_then(|u| builder.index(&u, true));
    let nodes = doc.nodes();
    let mut ends: Vec<_> = (1..=nodes.len()).collect();
    for i in (0..nodes.len()).rev() {
        if let Some(p) = nodes[i].parent_index() {
            ends[p] = ends[p].max(ends[i]);
        }
    }
    let mut i = 0;
    while i < nodes.len() {
        let end = ends[i];
        if nodes[i].marks.has(Marks::BYLINE) {
            i = end;
            continue;
        }
        if nodes[i].marks.has(Marks::CAPTION)
            && i > 0
            && nodes[i - 1].role == Role::Image
            && nodes[i - 1].parent == nodes[i].parent
        {
            i = end;
            continue;
        }
        if builder.content.keep[i] {
            if builder.reading.blocks.len() >= MAX_BLOCKS || builder.remaining == 0 {
                builder.reading.truncated = true;
                break;
            }
            if let Some(block) = builder.block(i, end) {
                builder.reading.blocks.push(block);
                if !matches!(nodes[i].role, Role::Document) {
                    // Paragraphs can contain an inline picture alongside their text.
                    if nodes[i].role == Role::Paragraph {
                        for (j, node) in nodes.iter().enumerate().take(end).skip(i + 1) {
                            if builder.content.keep[j]
                                && node.role == Role::Image
                                && builder.reading.blocks.len() < MAX_BLOCKS
                            {
                                if let Some(image) = builder.block(j, j + 1) {
                                    builder.reading.blocks.push(image);
                                }
                            }
                        }
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    if builder.words == 0 {
        return None;
    }
    builder.reading.minutes = builder.words.div_ceil(200).max(1) as u16;
    Some(builder.reading)
}
