//! A public page as its words: headings, paragraphs, list items and table
//! rows in reading order, without menus, scripts, forms and site chrome.
//! What it returns is untrusted text.
use crate::{Expect, PublicBody, PublicReader, ReadRefusal, ReadRequest, ReadSession, Robots};
use dom_query::{Document, NodeRef};
use std::{collections::HashSet, time::Instant};
use url::Url;

/// Bytes of text one page keeps.
pub const MAX_PAGE_TEXT: usize = 96 * 1024;
const MAX_BLOCKS: usize = 3000;
/// As many pictures of a page are told of.
const MAX_SHOWN: usize = 24;
const MAX_DEPTH: usize = 160;
const PAGE_BYTES: usize = 3 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageBlock {
    /// A heading, or the head row of a table: what the blocks after it are
    /// about.
    pub heading: bool,
    pub text: String,
}

/// A picture as it stands on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageShown {
    /// The heading it stands under.
    pub under: String,
    /// What it says it shows, and the words of its file.
    pub says: String,
    pub url: Url,
}

#[derive(Clone, Debug, Default)]
pub struct PageWords {
    pub title: String,
    /// The day the page says it was published or last changed.
    pub dated: Option<String>,
    /// The picture the page names for itself.
    pub picture: Option<Url>,
    /// Those that stand in what it says, in its order.
    pub shown: Vec<PageShown>,
    pub blocks: Vec<PageBlock>,
    /// The page's own structured records, as written.
    pub records: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageRefusal {
    Robots,
    Read(ReadRefusal),
    /// Nothing to read without running the page.
    Empty,
}

/// Reads one page for its words. The site's robots rules are kept. A page that
/// only leads on to another of the same site is followed, once.
pub async fn read_page(
    reader: &PublicReader,
    url: Url,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> Result<(Url, PageWords), PageRefusal> {
    let (address, words, next) = read(reader, url, deadline, allows).await?;
    let on = match next.filter(|next| allows(next)) {
        Some(next) => read(reader, next, deadline, allows).await.ok(),
        None => None,
    };
    let (address, words) = on
        .filter(|(_, words, _)| !words.blocks.is_empty())
        .map_or((address, words), |(address, words, _)| (address, words));
    if words.blocks.is_empty() {
        return Err(PageRefusal::Empty);
    }
    Ok((address, words))
}

async fn read(
    reader: &PublicReader,
    url: Url,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> Result<(Url, PageWords, Option<Url>), PageRefusal> {
    let body = body(reader, url, Expect::Document, deadline, allows).await?;
    tokio::task::spawn_blocking(move || {
        let words = words(&body);
        let markdown = body.media_type.as_deref() == Some("text/markdown");
        let next = (!markdown)
            .then(|| decoded(&body.bytes, body.charset.as_deref()))
            .and_then(|html| leads_on(&body.final_url, &html, &words));
        (body.final_url, words, next)
    })
    .await
    .map_err(|_| PageRefusal::Empty)
}

/// Whether the site's robots rules leave this page to our own reader.
pub async fn permits(
    reader: &PublicReader,
    url: &Url,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> bool {
    allows(url)
        && rules(&reader.session(), url, deadline, allows)
            .await
            .allows(url)
}

/// Reads one file for its words as they are written. The robots rules are kept.
pub async fn read_text(
    reader: &PublicReader,
    url: Url,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> Result<String, PageRefusal> {
    let body = body(reader, url, Expect::Text, deadline, allows).await?;
    let mut text = decoded(&body.bytes, body.charset.as_deref());
    text.truncate(text.floor_char_boundary(MAX_PAGE_TEXT));
    Ok(text)
}

/// A site without rules, or whose rules cannot be read, is asked anyway.
async fn rules(
    session: &ReadSession,
    url: &Url,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> Robots {
    let mut address = url.clone();
    address.set_path("/robots.txt");
    address.set_query(None);
    address.set_fragment(None);
    let robots = ReadRequest {
        url: address,
        expect: Expect::Text,
        max_bytes: crate::robots::MAX_ROBOTS_BYTES,
        deadline,
    };
    match session.read_with_redirect_policy(robots, allows).await {
        Ok(body) => Robots::parse(&String::from_utf8_lossy(&body.bytes)),
        Err(_) => Robots::default(),
    }
}

async fn body(
    reader: &PublicReader,
    url: Url,
    expect: Expect,
    deadline: Instant,
    allows: &(dyn Fn(&Url) -> bool + Sync),
) -> Result<PublicBody, PageRefusal> {
    if !allows(&url) {
        return Err(PageRefusal::Read(ReadRefusal::NotPublicHttps));
    }
    let session = reader.session();
    let rules = rules(&session, &url, deadline, allows).await;
    if !rules.allows(&url) {
        return Err(PageRefusal::Robots);
    }
    session
        .read_with_redirect_policy(
            ReadRequest {
                url: url.clone(),
                expect,
                max_bytes: PAGE_BYTES,
                deadline,
            },
            &|next| allows(next) && (next.origin() != url.origin() || rules.allows(next)),
        )
        .await
        .map_err(PageRefusal::Read)
}

/// More words than this are a page of its own, whatever it leads to.
const FORWARDS: usize = 300;

/// Where a page leads that says nothing itself: by its own refresh, or by the
/// one address it names. Only ever within its site.
fn leads_on(base: &Url, html: &str, words: &PageWords) -> Option<Url> {
    let says: usize = words.blocks.iter().map(|b| b.text.len()).sum();
    if says > FORWARDS || html.len() > 64 * 1024 {
        return None;
    }
    let doc = Document::from(html);
    let within = |to: &str| {
        let mut to = base.join(to.trim()).ok()?;
        to.set_fragment(None);
        let mut here = base.clone();
        here.set_fragment(None);
        (to != here && one_site(base, &to)).then_some(to)
    };
    let refresh = doc.select("meta[http-equiv]").iter().find_map(|meta| {
        let is = meta.attr("http-equiv")?;
        let content = meta.attr("content")?.to_string();
        let (after, to) = content.split_once([';', ','])?;
        let soon = after.trim().parse::<f32>().is_ok_and(|s| s <= 10.);
        let to = to.trim();
        let named = to.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("url"));
        let to = match named {
            true => to[3..].trim_start().strip_prefix('=')?.trim(),
            false => to,
        };
        let to = to.trim_matches(['\'', '"']);
        (is.eq_ignore_ascii_case("refresh") && soon).then(|| within(to))?
    });
    refresh.or_else(|| {
        let mut to = HashSet::new();
        for link in doc.select("a[href]").iter() {
            let href = link.attr("href")?;
            if href.starts_with('#') {
                continue;
            }
            to.insert(base.join(href.trim()).ok()?);
            if to.len() > 1 {
                return None;
            }
        }
        // It has to say that it moved, or say nothing at all.
        let moved = says == 0 || {
            let said = words.blocks.iter().map(|b| b.text.to_lowercase());
            let said = format!("{} {}", words.title, said.collect::<Vec<_>>().join(" "));
            let said = said.to_lowercase();
            ["redirect", "moved", "click here", "latest", "continue to"]
                .iter()
                .any(|word| said.contains(word))
        };
        within(to.into_iter().next().filter(|_| moved)?.as_str())
    })
}

/// One host, the same with and without "www.", or a part of the other.
fn one_site(a: &Url, b: &Url) -> bool {
    let host = |url: &Url| {
        let host = url.host_str()?.trim_end_matches('.').to_owned();
        Some(host.strip_prefix("www.").map_or(host.clone(), Into::into))
    };
    let (Some(a_host), Some(b_host)) = (host(a), host(b)) else {
        return false;
    };
    let part = |of: &str, whole: &str| {
        whole.contains('.')
            && of
                .strip_suffix(whole)
                .is_some_and(|rest| rest.ends_with('.'))
    };
    b.scheme() == a.scheme()
        && b.port() == a.port()
        && (a_host == b_host || part(&a_host, &b_host) || part(&b_host, &a_host))
}

fn words(body: &PublicBody) -> PageWords {
    let text = decoded(&body.bytes, body.charset.as_deref());
    if body.media_type.as_deref() == Some("text/markdown") {
        from_markdown(&text)
    } else {
        from_html(&body.final_url, &text)
    }
}

/// Pages that are not UTF-8 and say so are read as Latin letters, which
/// covers the Western encodings still in use.
fn decoded(bytes: &[u8], charset: Option<&str>) -> String {
    let latin = |name: &str| {
        let name = name.to_ascii_lowercase();
        name.contains("8859-1") || name.contains("windows-1252") || name.contains("latin1")
    };
    let declared = charset.map_or_else(
        || latin(&String::from_utf8_lossy(&bytes[..bytes.len().min(1024)])),
        latin,
    );
    match std::str::from_utf8(bytes) {
        Err(_) if declared => bytes
            .iter()
            .map(|b| if *b == 0x80 { '€' } else { char::from(*b) })
            .collect(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

pub fn from_html(base: &Url, html: &str) -> PageWords {
    let doc = Document::from(html);
    let meta = |names: &[&str]| {
        names.iter().find_map(|name| {
            let found = doc.select(&format!("meta[property='{name}'], meta[name='{name}']"));
            let value = found.attr("content")?;
            let value = line(&value);
            (!value.is_empty()).then_some(value)
        })
    };
    let title = meta(&["og:title"])
        .or_else(|| Some(line(&doc.select("title").first().text())).filter(|t| !t.is_empty()))
        .or_else(|| Some(line(&doc.select("h1").first().text())).filter(|t| !t.is_empty()))
        .map(|t| page_title(&t))
        .unwrap_or_default();
    let mut page = PageWords {
        title,
        dated: meta(&["article:modified_time", "article:published_time", "date"])
            .and_then(|d| d.get(..10).map(str::to_owned))
            .filter(|d| d.bytes().all(|b| b.is_ascii_digit() || b == b'-')),
        picture: meta(&["og:image", "og:image:url", "twitter:image"])
            .and_then(|src| base.join(&src).ok())
            .filter(|u| u.scheme() == "https"),
        shown: Vec::new(),
        blocks: Vec::new(),
        records: doc
            .select("script[type='application/ld+json']")
            .iter()
            .take(16)
            .map(|s| s.text().to_string())
            .filter(|s| s.len() <= 256 * 1024)
            .collect(),
    };
    let content = |selector: &str| {
        doc.select(selector)
            .nodes()
            .iter()
            .map(|n| (n.text().split_whitespace().map(str::len).sum::<usize>(), *n))
            .max_by_key(|(len, _)| *len)
    };
    let body = content("body");
    let root = content("main, [role='main'], article")
        .filter(|(len, _)| *len >= 600 || body.as_ref().is_some_and(|(all, _)| len * 2 > *all))
        .or(body)
        .map_or_else(|| doc.root(), |(_, n)| n);
    let mut walk = Walk {
        base: Some(base.clone()),
        ..Walk::default()
    };
    walk.node(&root, 0);
    walk.flush(false);
    (page.blocks, page.shown) = (walk.blocks, walk.shown);
    page
}

/// The words of a page given as Markdown: pictures go, links keep their
/// words, headings and emphasis lose their marks.
pub fn from_markdown(text: &str) -> PageWords {
    let mut walk = Walk::default();
    let mut title = String::new();
    let mut fenced = false;
    for raw in text.lines() {
        let raw = raw.trim();
        if raw.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        let table = raw.starts_with('|');
        if table && raw.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
            continue;
        }
        let heading = !fenced && raw.starts_with('#');
        let words = if fenced {
            raw.to_owned()
        } else {
            marks_off(raw.trim_start_matches(['#', '>', ' ']).trim_matches('|'))
        };
        let words = words
            .strip_prefix("- ")
            .or_else(|| words.strip_prefix("* "))
            .unwrap_or(&words)
            .to_owned();
        if words.contains("://") {
            continue;
        }
        if heading && title.is_empty() {
            title = page_title(&words);
        }
        walk.push(&words, heading);
    }
    PageWords {
        title,
        blocks: walk.blocks,
        ..PageWords::default()
    }
}

fn marks_off(mut rest: &str) -> String {
    let mut words = String::with_capacity(rest.len());
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("![") {
            rest = after
                .find("](")
                .and_then(|at| after[at..].find(')').map(|end| &after[at + end + 1..]))
                .unwrap_or("");
            continue;
        }
        if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close..].find(')')
        {
            words.push_str(&marks_off(&rest[1..close]));
            rest = &rest[close + end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**").or_else(|| rest.strip_prefix("__")) {
            rest = after;
            continue;
        }
        // "\-" and "\*" are escapes, not words.
        if c == '\\'
            && let Some(next) = rest[1..].chars().next()
            && next.is_ascii_punctuation()
        {
            words.push(next);
            rest = &rest[1 + next.len_utf8()..];
            continue;
        }
        if c != '`' {
            words.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    words
}

/// Some sites write their markup into the title as words.
pub fn page_title(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(at) = rest.find('<') {
        let tag = &rest[at + 1..];
        let opens = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match tag.find('>').filter(|_| opens) {
            Some(end) => {
                out.push_str(&rest[..at]);
                rest = &tag[end + 1..];
            }
            None => {
                out.push_str(&rest[..=at]);
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    line(&out)
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Walk {
    blocks: Vec<PageBlock>,
    bytes: usize,
    seen: HashSet<String>,
    buf: String,
    /// Characters of `buf` inside links.
    linked: usize,
    in_link: bool,
    /// Where its pictures are, if they are wanted.
    base: Option<Url>,
    shown: Vec<PageShown>,
    under: String,
}

/// The largest of the files an image names.
fn file_of(node: &NodeRef) -> Option<String> {
    let mut set = ["srcset", "data-srcset"].into_iter();
    let set = set.find_map(|name| node.attr(name));
    let largest = set.as_deref().and_then(|set| {
        let files = set.split(", ").filter_map(|one| {
            let mut words = one.split_whitespace();
            let file = words.next()?.to_owned();
            let size = words.next().unwrap_or("1x");
            let size: f32 = size.trim_end_matches(['w', 'x']).parse().ok()?;
            Some((file, size))
        });
        files
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(file, _)| file)
    });
    let named = ["data-src", "data-original", "src"].into_iter();
    let mut named = named.filter_map(|name| node.attr(name).map(|file| file.to_string()));
    largest.or_else(|| named.find(|file| !file.starts_with("data:")))
}

/// Whether a file is a mark, a face or an advert, and shows no thing.
pub fn is_mark(words: &str) -> bool {
    let words = words.to_ascii_lowercase();
    let marks = "icon logo avatar author badge sprite placeholder banner advert award rating flag \
        emoji pixel.gif spacer";
    marks.split_whitespace().any(|mark| words.contains(mark))
        || [".svg", ".gif"].iter().any(|end| words.ends_with(end))
}

impl Walk {
    fn full(&self) -> bool {
        self.blocks.len() >= MAX_BLOCKS || self.bytes >= MAX_PAGE_TEXT
    }

    fn push(&mut self, text: &str, heading: bool) {
        let text = line(text);
        if self.full()
            || !text.chars().any(char::is_alphanumeric)
            || !self.seen.insert(text.clone())
        {
            return;
        }
        let mut end = text.len().min(MAX_PAGE_TEXT - self.bytes);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.bytes += end;
        self.blocks.push(PageBlock {
            heading,
            text: text[..end].to_owned(),
        });
    }

    fn flush(&mut self, heading: bool) {
        let text = std::mem::take(&mut self.buf);
        let linked = std::mem::take(&mut self.linked);
        let length = text.split_whitespace().map(str::len).sum::<usize>();
        // A line that is nothing but a link is a menu or a teaser, unless it
        // carries a figure.
        let menu = !heading
            && linked * 10 >= length * 9
            && length < 100
            && !text.contains(['$', '€', '£', '¥', '%']);
        if !menu {
            self.push(&text, heading);
        }
    }

    fn picture(&mut self, node: &NodeRef) {
        const SMALL: u32 = 120;
        let Some(base) = self.base.as_ref().filter(|_| self.shown.len() < MAX_SHOWN) else {
            return;
        };
        let url = file_of(node).and_then(|file| base.join(&file).ok());
        let Some(url) = url.filter(|url| url.scheme() == "https" && url.as_str().len() < 2048)
        else {
            return;
        };
        let side = |name: &str| node.attr(name)?.parse::<u32>().ok();
        let is_small = [side("width"), side("height")];
        let is_small = is_small.iter().flatten().any(|side| *side < SMALL);
        let alt = line(&node.attr("alt").unwrap_or_default());
        let file = url.path().rsplit('/').next().unwrap_or_default();
        if is_small || is_mark(url.path()) || is_mark(&alt) {
            return;
        }
        let says: String = format!("{alt} {}", file.replace(['-', '_', '+'], " "));
        let says = says.trim().chars().take(200).collect();
        if !self.shown.iter().any(|shown| shown.url == url) {
            let under = self.under.clone();
            self.shown.push(PageShown { under, says, url });
        }
    }

    fn node(&mut self, node: &NodeRef, depth: usize) {
        if self.full() || depth > MAX_DEPTH {
            return;
        }
        if node.is_text() {
            let text = node.text();
            if self.in_link {
                self.linked += text.split_whitespace().map(str::len).sum::<usize>();
            }
            self.buf.push_str(&text);
            return;
        }
        if !node.is_element() {
            for child in node.children_it(false) {
                self.node(&child, depth + 1);
            }
            return;
        }
        let name = node.node_name().unwrap_or_default();
        let name = name.as_ref();
        if skipped(node, name) {
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush(false);
                let text = node.text();
                self.push(&text, true);
                self.under = line(&text).chars().take(160).collect();
                self.children_shown(node);
            }
            "img" => self.picture(node),
            "table" => {
                self.flush(false);
                self.table(node, depth);
            }
            "pre" => {
                self.flush(false);
                for row in node.text().lines() {
                    self.push(row, false);
                }
            }
            "br" => self.buf.push(' '),
            "a" => {
                let outer = std::mem::replace(&mut self.in_link, true);
                self.children(node, depth);
                self.in_link = outer;
            }
            "p" | "li" | "dt" | "dd" | "blockquote" | "figcaption" | "summary" | "caption"
            | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "ul"
            | "ol" | "dl" | "figure" | "details" | "address" | "tr" | "td" | "th" | "fieldset" => {
                self.flush(false);
                self.children(node, depth);
                self.flush(false);
            }
            // Neighbours set apart only by style read as one word otherwise.
            "span" | "strong" | "em" | "b" | "small" | "time" | "data" => {
                if self.buf.ends_with(char::is_alphanumeric)
                    && node.text().starts_with(char::is_uppercase)
                {
                    self.buf.push(' ');
                }
                self.children(node, depth);
            }
            _ => self.children(node, depth),
        }
    }

    fn children_shown(&mut self, node: &NodeRef) {
        for child in node.find(&["img"]) {
            self.picture(&child);
        }
    }

    fn children(&mut self, node: &NodeRef, depth: usize) {
        for child in node.children_it(false) {
            self.node(&child, depth + 1);
        }
    }

    fn table(&mut self, node: &NodeRef, depth: usize) {
        let mut rows = Vec::new();
        rows_of(node, &mut rows, 0);
        // A table that only lays the page out holds other blocks.
        let layout = rows.iter().any(|r| {
            r.children_it(false)
                .any(|c| c.text().len() > 1500 || !c.find(&["table"]).is_empty())
        });
        if layout {
            return self.children(node, depth);
        }
        for (i, row) in rows.iter().enumerate() {
            let cells: Vec<(bool, String)> = row
                .children_it(false)
                .filter_map(|c| {
                    let name = c.node_name()?;
                    let head = name.as_ref() == "th";
                    (head || name.as_ref() == "td").then(|| (head, line(&spaced(&c))))
                })
                .collect();
            let heading = i == 0 && cells.len() > 1 && cells.iter().all(|(h, _)| *h);
            let words: Vec<_> = cells
                .into_iter()
                .map(|(_, t)| t)
                .filter(|t| !t.is_empty())
                .collect();
            let words = match words.as_slice() {
                [label, value] if !heading => {
                    format!("{}: {value}", label.trim_end_matches(':'))
                }
                _ => words.join(" | "),
            };
            self.push(&words, heading);
        }
    }
}

fn rows_of<'a>(node: &NodeRef<'a>, rows: &mut Vec<NodeRef<'a>>, depth: usize) {
    for child in node.children_it(false) {
        if child.has_name("tr") {
            if rows.len() < 400 {
                rows.push(child);
            }
        } else if depth < 2 && child.is_element() {
            rows_of(&child, rows, depth + 1);
        }
    }
}

/// A cell's words, with a space where an element ends.
fn spaced(node: &NodeRef) -> String {
    let mut out = String::new();
    for n in node.descendants_it() {
        if n.is_text()
            && !n
                .parent()
                .is_some_and(|p| p.has_name("script") || p.has_name("style"))
        {
            out.push_str(&n.text());
            out.push(' ');
        }
    }
    out
}

/// Chrome, controls and anything the page keeps out of sight.
fn skipped(node: &NodeRef, name: &str) -> bool {
    if matches!(
        name,
        "script"
            | "style"
            | "noscript"
            | "template"
            | "svg"
            | "canvas"
            | "iframe"
            | "nav"
            | "form"
            | "button"
            | "select"
            | "textarea"
            | "input"
            | "dialog"
            | "video"
            | "audio"
            | "footer"
    ) || (name == "header" && node.find(&["h1"]).is_empty())
        || node.has_attr("hidden")
        || node.attr("aria-hidden").is_some_and(|v| &*v == "true")
        || node.attr("role").is_some_and(|r| {
            matches!(
                &*r,
                "navigation" | "banner" | "contentinfo" | "dialog" | "search" | "menu"
            )
        })
        || node
            .attr("style")
            .is_some_and(|s| s.replace(' ', "").contains("display:none"))
    {
        return true;
    }
    let mut marks = node.attr("id").map(|v| v.to_string()).unwrap_or_default();
    if let Some(class) = node.attr("class") {
        marks.push(' ');
        marks.push_str(&class);
    }
    marks
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "cookie"
                    | "cookies"
                    | "consent"
                    | "newsletter"
                    | "breadcrumb"
                    | "breadcrumbs"
                    | "related"
                    | "recommended"
                    | "advert"
                    | "advertisement"
                    | "sidebar"
                    | "navbar"
                    | "comments"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_leaves_the_markup_written_into_it() {
        let base = Url::parse("https://example.com/").unwrap();
        let of = |title: &str| from_html(&base, &format!("<title>{title}</title>")).title;
        assert_eq!(
            of("&lt;span class=\"x\"&gt;Prices&lt;/span&gt; today"),
            "Prices today"
        );
        assert_eq!(
            from_markdown("# <span class='x'>Prices</span> today").title,
            "Prices today"
        );
        assert_eq!(of("Under &lt; 450 &gt; and more"), "Under < 450 > and more");
    }

    #[test]
    fn a_page_that_only_forwards_names_where_it_leads_within_its_site() {
        let base = Url::parse("https://blog.example.com/releases/latest/").unwrap();
        let on = |html: &str| {
            let to = leads_on(&base, html, &from_html(&base, html));
            to.map(|to| to.to_string())
        };
        let there = Some("https://blog.example.com/2026/12/11/release/".to_owned());
        let refresh = r#"<title>Redirect</title>
            <meta http-equiv="Refresh" content="0; URL='/2026/12/11/release/'">
            <p><a href="/2026/12/11/release/">Click here</a> to be redirected.</p>"#;
        assert_eq!(on(refresh), there);
        let link = r#"<title>Moved</title><a href="/2026/12/11/release/">The latest</a>"#;
        assert_eq!(on(link), there);
        let www = r#"<meta http-equiv=refresh content="1;url=https://www.example.com/a">"#;
        assert_eq!(on(www), Some("https://www.example.com/a".into()));

        // Away from the site, back to itself, much later, or a page of its own.
        for no in [
            r#"<meta http-equiv=refresh content="0; url=https://example.net/">"#,
            r#"<meta http-equiv=refresh content="0; url=https://notexample.com/">"#,
            r#"<meta http-equiv=refresh content="0; url=http://blog.example.com/a">"#,
            r##"<meta http-equiv=refresh content="0; url=#top">"##,
            r#"<meta http-equiv=refresh content="600; url=/a">"#,
            r#"<meta http-equiv=refresh content="30">"#,
            r#"<title>Moved</title><a href="/a">One</a> <a href="/b">Two</a>"#,
            r#"<p>Nothing was found for this day.</p><a href="/a">Home</a>"#,
        ] {
            assert_eq!(on(no), None, "{no}");
        }
        let long = format!("{refresh}<p>{}</p>", "It says much more. ".repeat(30));
        assert_eq!(on(&long), None);
    }

    #[test]
    fn a_page_gives_its_words_prices_and_tables_without_its_chrome() {
        let base = Url::parse("https://shop.example.com/headphones").unwrap();
        let html = r#"<html><head><title>Best headphones</title>
            <meta property="article:modified_time" content="2026-11-02T10:00:00Z">
            <meta property="og:image" content="/lead.jpg">
            <script type="application/ld+json">{"@type":"Product"}</script></head><body>
            <nav><a href="/">Home</a></nav>
            <div class="cookie-notice"><p>We use cookies.</p></div>
            <main><header><h1>Best headphones</h1></header>
            <ul class="menu"><li><a href="/a">Cameras and lenses</a></li></ul>
            <p>The <b>Quiet One</b> costs <span>$349.99</span><span>.</span> It is light.</p>
            <table><tr><th>Model</th><th>Price</th><th>Battery</th></tr>
            <tr><td>Quiet One</td><td>$349.99</td><td>30 hours</td></tr></table>
            <table><tr><td>Weight</td><td>250 g</td></tr></table>
            <script>track()</script><p hidden>secret</p>
            <p>The Quiet One costs $349.99. It is light.</p>
            <h2>Quiet One</h2><img src="/a/author-jo.jpg" alt="Jo"><img width=40 src="/c.jpg">
            <picture><img alt="On a table" srcset="/s/quiet-one.jpg 320w, /b/quiet-one.jpg 1280w">
            </picture><img src="http://shop.example.com/plain.jpg"></main>
            <footer>All rights reserved</footer></body></html>"#;
        let page = from_html(&base, html);
        assert_eq!(page.title, "Best headphones");
        assert_eq!(page.dated.as_deref(), Some("2026-11-02"));
        assert_eq!(
            page.picture.as_ref().map(Url::as_str),
            Some("https://shop.example.com/lead.jpg")
        );
        assert_eq!(page.records.len(), 1);
        let shown = page.shown.iter();
        let shown: Vec<_> = shown
            .map(|s| (s.under.as_str(), s.says.as_str(), s.url.path()))
            .collect();
        let want = ("Quiet One", "On a table quiet one.jpg", "/b/quiet-one.jpg");
        assert_eq!(shown, [want]);
        let lines: Vec<_> = page
            .blocks
            .iter()
            .map(|b| (b.heading, b.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (true, "Best headphones"),
                (false, "The Quiet One costs $349.99. It is light."),
                (true, "Model | Price | Battery"),
                (false, "Quiet One | $349.99 | 30 hours"),
                (false, "Weight: 250 g"),
                (true, "Quiet One"),
            ]
        );
    }

    #[test]
    fn markdown_keeps_words_and_rows_and_drops_marks() {
        let page = from_markdown(
            "# Prices\n\n![logo](https://x.test/a.png)\n\nSee **the** [price list](https://x.test/p).\n\n| Plan | Price |\n|---|---|\n| Pro | $10 |\n",
        );
        let lines: Vec<_> = page.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(page.title, "Prices");
        assert_eq!(
            lines,
            ["Prices", "See the price list.", "Plan | Price", "Pro | $10"]
        );
    }

    #[test]
    fn a_hostile_page_is_bounded() {
        let base = Url::parse("https://example.com/").unwrap();
        let deep = format!("{}word{}", "<div>".repeat(5000), "</div>".repeat(5000));
        assert!(from_html(&base, &deep).blocks.len() <= 1);
        let wide = (0..9000)
            .map(|i| format!("<p>{i} {}</p>", "word ".repeat(20)))
            .collect::<String>();
        let page = from_html(&base, &wide);
        let bytes: usize = page.blocks.iter().map(|b| b.text.len()).sum();
        assert!(page.blocks.len() <= MAX_BLOCKS && bytes <= MAX_PAGE_TEXT);
    }
}
