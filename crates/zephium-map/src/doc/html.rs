use super::*;
use arena::NodeRef;
use std::borrow::Cow;
mod arena;
mod decode;
mod picture;
mod sink;
pub mod steps;
mod watch;
pub use watch::watch_text;

const GENERIC_TEXT_CHILDREN: usize = 8;
const FORMATTING_TAGS: &[&str] = &[
    "b", "i", "em", "u", "s", "small", "mark", "code", "sub", "sup", "wbr",
];

impl Doc {
    pub fn from_html(
        page: &Url,
        bytes: &[u8],
        charset_label: Option<&str>,
        limits: DocLimits,
    ) -> Result<Self, DocError> {
        let mut builder = DocBuilder::new(page, limits)?;
        if bytes.len() > limits.input_bytes as usize {
            return Err(DocError::Input);
        }
        let dom = decode::parse(bytes, charset_label, limits);
        builder.doc.truncations.merge(dom.truncations);
        let mut base = page.clone();
        let Some(root) = dom
            .node(0)
            .children()
            .find(|n| tag_is(n, "html") && !hidden(n))
        else {
            builder.doc.truncated |= dom.stopped || dom.lifted;
            return Ok(builder.finish());
        };
        builder.doc.head.language = link_language(&root).map(str::to_owned);
        if let Some(head) = root.children().find(|n| tag_is(n, "head") && !hidden(n)) {
            if let Some(element) = head
                .children()
                .find(|n| tag_is(n, "base") && !hidden(n) && n.has_attr("href"))
                && let Some(url) = builder
                    .resolve(&element, "href", page)
                    .filter(|u| u.origin() == page.origin())
            {
                base = url;
            }
            if builder.doc.truncated {
                return Err(DocError::Url {
                    error: KeyError::UrlLength,
                });
            }
            for n in head.children().filter(|n| !n.is_text() && !hidden(n)) {
                builder.head_element(&n, &base);
            }
            builder.doc.head.truncated = std::mem::take(&mut builder.doc.truncated);
        }
        let body = root.children().find(|n| tag_is(n, "body")).or_else(|| {
            (dom.lifted && limits.arena_depth as usize == 1)
                .then(|| dom.node(0).children().find(|n| tag_is(n, "body")))
                .flatten()
        });
        if let Some(body) = body {
            builder.walk(body, &base)?;
        }
        builder.doc.truncated |= dom.stopped || dom.lifted;
        Ok(builder.finish())
    }
}

fn tag_is(node: &NodeRef, tag: &str) -> bool {
    node.tag() == tag
}
fn aria_hidden(n: &NodeRef) -> bool {
    n.attr("aria-hidden")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

fn hidden(n: &NodeRef) -> bool {
    n.hidden_by_lift()
        || n.has_attr("hidden")
        || aria_hidden(n)
        || tag_is(n, "input")
            && n.attr("type")
                .is_some_and(|v| v.eq_ignore_ascii_case("hidden"))
}

fn chrome(n: &NodeRef) -> bool {
    n.attr("role").is_some_and(|v| {
        v.split_ascii_whitespace()
            .any(|t| t.eq_ignore_ascii_case("note"))
    }) || ["class", "id"]
        .into_iter()
        .filter_map(|a| n.attr(a))
        .flat_map(str::split_ascii_whitespace)
        .any(|token| {
            matches!(
                token,
                "ambox"
                    | "hatnote"
                    | "mw-editsection"
                    | "navbox"
                    | "metadata"
                    | "noprint"
                    | "sr-only"
                    | "visually-hidden"
                    | "screen-reader-only"
                    | "screen-reader-text"
            ) || author_chrome(token)
                || banner_token(token)
        })
}

fn author_chrome(token: &str) -> bool {
    let mut parts = token.split(['-', '_']);
    let author = parts
        .clone()
        .any(|part| matches!(part, "author" | "byline"));
    let bio = parts
        .clone()
        .any(|part| matches!(part, "bio" | "biography"));
    (author
        && (bio
            || parts
                .clone()
                .any(|part| matches!(part, "avatar" | "tooltip" | "card"))))
        || (bio && parts.any(|part| part == "tooltip"))
}

fn author_link(n: &NodeRef) -> bool {
    tag_is(n, "a")
        && n.attr("rel").is_some_and(|v| {
            v.split_ascii_whitespace()
                .any(|p| p.eq_ignore_ascii_case("author"))
        })
}

fn byline(n: &NodeRef) -> bool {
    if !matches!(
        n.tag(),
        "div" | "p" | "span" | "a" | "address" | "ul" | "li" | "section"
    ) {
        return false;
    }
    let marked = |token: &str| {
        token
            .split(['-', '_'])
            .any(|part| matches!(part, "byline" | "bylines"))
            || matches!(token, "author" | "author-name" | "article-author")
    };
    if author_link(n)
        || ["class", "id"]
            .iter()
            .filter_map(|key| n.attr(key))
            .flat_map(str::split_ascii_whitespace)
            .any(marked)
        || n.attr("itemprop")
            .is_some_and(|v| v.split_ascii_whitespace().any(|p| p == "author"))
    {
        return true;
    }
    if !matches!(n.tag(), "p" | "div" | "span") {
        return false;
    }
    let mut credit = false;
    let mut link = false;
    for (i, child) in n.children().enumerate() {
        if i == GENERIC_TEXT_CHILDREN {
            return false;
        }
        if tag_is(&child, "a") && child.has_attr("href") {
            link = true;
            credit |= author_link(&child);
        } else if child.is_text() {
            match child.text().trim() {
                "" => {}
                word if word.eq_ignore_ascii_case("by") => credit = true,
                _ => return false,
            }
        } else if !tag_is(&child, "img") {
            return false;
        }
    }
    link && credit
}

fn banner_token(token: &str) -> bool {
    const SUBJECT: &[&str] = &["cookie", "cookies", "consent", "promo", "newsletter"];
    const WIDGET: &[&str] = &[
        "banner",
        "bar",
        "dialog",
        "modal",
        "notice",
        "overlay",
        "popup",
        "message",
        "signup",
        "form",
        "wrapper",
        "container",
        "preferences",
        "consent",
    ];
    let parts = token.split(['-', '_']);
    let has = |words: &[&str]| {
        parts
            .clone()
            .any(|part| words.iter().any(|w| part.eq_ignore_ascii_case(w)))
    };
    token.starts_with("onetrust-")
        || token.eq_ignore_ascii_case("CybotCookiebotDialog")
        || SUBJECT.iter().any(|word| token.eq_ignore_ascii_case(word))
        || (has(SUBJECT) && has(WIDGET))
        || [
            "cookiebanner",
            "consentbanner",
            "promobanner",
            "newsletterbanner",
            "cookieconsent",
        ]
        .iter()
        .any(|word| token.eq_ignore_ascii_case(word))
}

fn prose_space(prev: &str, next: char) -> bool {
    !prev.ends_with('(') && !matches!(next, '.' | ',' | ';' | ':' | '!' | '?' | ')')
}

fn icon_size(n: &NodeRef, touch: bool) -> u32 {
    if !touch || n.clipped("sizes") {
        return 0;
    }
    n.attr("sizes")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .take(16)
        .filter_map(|size| {
            let (w, h) = size.split_once(['x', 'X'])?;
            let w = w.parse::<u32>().ok()?;
            (w == h.parse::<u32>().ok()?).then_some(w)
        })
        .max()
        .unwrap_or(0)
}

fn excluded(marks: Marks) -> bool {
    marks.has(Marks::GENERATED) || marks.has(Marks::SPONSORED)
}

fn marked_action(n: &NodeRef) -> bool {
    n.has_attr("download")
        || n.attr("class").is_some_and(|v| {
            v.split_ascii_whitespace()
                .any(|t| t.eq_ignore_ascii_case("cta"))
        })
}

fn ancillary(n: &NodeRef, in_link: impl FnOnce() -> bool) -> bool {
    matches!(n.tag(), "caption" | "figcaption")
        || tag_is(n, "cite") && !in_link()
        || ["id", "class", "role"]
            .iter()
            .filter_map(|a| n.attr(a))
            .flat_map(str::split_ascii_whitespace)
            .any(|s| {
                matches!(
                    s,
                    "hatnote"
                        | "disambig"
                        | "navbox"
                        | "toc"
                        | "reflist"
                        | "references"
                        | "doc-noteref"
                        | "doc-bibliography"
                        | "thumbcaption"
                ) || s == "reference"
                    && !(n.tag() == "a"
                        && n.has_attr("href")
                        && !n.attr("href").is_some_and(|v| v.starts_with("#cite")))
            })
}

fn omitted_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "template" | "noscript" | "svg" | "head"
    )
}

fn disclosure_content(n: &NodeRef<'_>) -> bool {
    !omitted_tag(n.tag()) && !excluded(marks(n)) && !excluded(n.lifted_marks())
}

fn disclosure_text(anchor: NodeRef<'_>) -> impl Iterator<Item = &str> {
    let mut pending: Vec<_> = anchor.children().next().map(Some).into_iter().collect();
    std::iter::from_fn(move || {
        while let Some(step) = pending.pop() {
            let Some(n) = step else { return Some(" ") };
            pending.extend(n.sibling().map(Some));
            if hidden(&n) || !disclosure_content(&n) {
                continue;
            }
            if n.is_text() {
                return Some(n.text());
            }
            if ancillary(&n, || true) || classify(&n, n.tag(), true) == Some(Role::Link) {
                continue;
            }
            let formatting = FORMATTING_TAGS.contains(&n.tag());
            if let Some(child) = n.children().next() {
                if !formatting {
                    pending.push(None);
                }
                pending.push(Some(child));
            }
            if !formatting {
                return Some(" ");
            }
        }
        None
    })
}

impl DocBuilder {
    fn resolve(&mut self, node: &NodeRef, attr: &str, base: &Url) -> Option<Url> {
        let raw = node.attr(attr)?;
        if node.clipped(attr) || raw.len() > self.limits.url_bytes as usize {
            self.record_truncation(Truncation::UrlBytes);
            return None;
        }
        if raw.trim().is_empty() {
            return None;
        }
        let url = base.join(raw).ok()?;
        match check_url(&url, self.limits.url_bytes as usize) {
            Ok(()) => Some(url),
            Err(KeyError::UrlLength) => {
                self.record_truncation(Truncation::UrlBytes);
                None
            }
            Err(_) => None,
        }
    }

    fn bounded_prefix<'a>(&mut self, value: &'a str, room: usize) -> &'a str {
        let end =
            value.floor_char_boundary(room.min(self.limits.text_bytes as usize - self.text_bytes));
        if end < value.len() {
            self.record_text_truncation(room);
        }
        &value[..end]
    }

    fn head_text(&mut self, value: &str, room: usize) -> String {
        let text = self.bounded_prefix(value, room);
        self.text_bytes += text.len();
        text.to_owned()
    }

    fn head_description(&mut self, raw: &str) -> Option<String> {
        let text =
            self.words_with_room(raw.chars(), 1024.min(self.limits.node_text_bytes as usize));
        self.text_bytes += text.len();
        crate::shown(&text, 1024)
    }

    fn head_element(&mut self, node: &NodeRef, base: &Url) {
        let limit = self.limits.node_text_bytes as usize;
        if node.loss() {
            self.mark_truncated();
        }
        match node.tag() {
            "title" if self.doc.head.title.is_empty() => {
                let raw = node
                    .children()
                    .find(|c| c.is_text())
                    .map_or("", |c| c.text());
                let value = self.words(raw.chars());
                self.doc.head.title = self.head_text(&value, limit);
            }
            "meta"
                if self.doc.head.title.is_empty()
                    && node
                        .attr("property")
                        .is_some_and(|v| v.eq_ignore_ascii_case("og:title")) =>
            {
                if let Some(value) = node.attr("content").filter(|_| !node.clipped("content")) {
                    let text = self.words(value.chars());
                    self.doc.head.title = self.head_text(&text, limit);
                }
            }
            "meta"
                if self.doc.head.site_name.is_empty()
                    && node
                        .attr("property")
                        .is_some_and(|v| v.eq_ignore_ascii_case("og:site_name")) =>
            {
                if let Some(value) = node.attr("content").filter(|_| !node.clipped("content")) {
                    let text = self.words(value.chars());
                    self.doc.head.site_name = self.head_text(&text, limit);
                }
            }
            "meta"
                if self.doc.head.application_name.is_empty()
                    && node
                        .attr("name")
                        .is_some_and(|s| s.eq_ignore_ascii_case("application-name")) =>
            {
                if let Some(value) = node.attr("content").filter(|_| !node.clipped("content")) {
                    let text = self.words(value.chars());
                    self.doc.head.application_name = self.head_text(&text, limit);
                }
            }
            "link" => {
                let rel = node.attr("rel").unwrap_or_default();
                let has = |word: &str| {
                    rel.split_ascii_whitespace()
                        .any(|v| v.eq_ignore_ascii_case(word))
                };
                let touch = has("apple-touch-icon") || has("apple-touch-icon-precomposed");
                if touch || has("icon") {
                    self.head_icon(node, base, touch);
                }
                if has("image_src") {
                    self.head_image_candidate(node, "href", base, 1);
                }
                if has("canonical") && self.doc.head.canonical.is_none() {
                    self.doc.head.canonical = self.resolve(node, "href", base);
                }
                if has("alternate") || has("feed") {
                    if self.doc.head.alternates.len() >= MAX_HEAD_ITEMS {
                        self.record_truncation(Truncation::HeadItems);
                        return;
                    }
                    if let Some(url) = self.resolve(node, "href", base) {
                        let mut attr =
                            |name| self.head_text(node.attr(name).unwrap_or_default(), limit);
                        let alternate = Alternate {
                            url,
                            media_type: attr("type"),
                            language: attr("hreflang"),
                            title: attr("title"),
                        };
                        self.doc.head.alternates.push(alternate);
                    }
                }
            }
            "script"
                if node
                    .attr("type")
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/ld+json")) =>
            {
                let raw = node
                    .children()
                    .find(|c| c.is_text())
                    .map_or("", |c| c.text());
                let list_full = self.doc.head.linked_data.len() >= MAX_HEAD_ITEMS;
                let text_full =
                    raw.len() > limit.min(self.limits.text_bytes as usize - self.text_bytes);
                if list_full {
                    self.record_truncation(Truncation::HeadItems);
                }
                if text_full {
                    self.record_text_truncation(limit);
                }
                if !node.loss() && !list_full && !text_full {
                    self.text_bytes += raw.len();
                    self.doc.head.linked_data.push(raw.to_string());
                }
            }
            "meta" => {
                self.head_image(node, base);
                self.publication_meta(node, "content");
                let name = node
                    .attr("property")
                    .or_else(|| node.attr("name"))
                    .unwrap_or_default();
                let Some(raw) = node.attr("content").filter(|_| !node.clipped("content")) else {
                    return;
                };

                match name.to_ascii_lowercase().as_str() {
                    "description" if !self.meta_description => {
                        if let Some(text) = self.head_description(raw) {
                            self.doc.head.description = Some(text);
                            self.meta_description = true;
                        }
                    }
                    "og:description" if self.doc.head.description.is_none() => {
                        self.doc.head.description = self.head_description(raw)
                    }
                    "og:type" if self.doc.head.kind.is_none() => {
                        self.doc.head.kind = crate::shown(&self.head_text(raw, limit.min(80)), 80)
                    }
                    "og:video" | "og:video:url" | "og:video:secure_url" => {
                        self.doc.head.video |= !raw.trim().is_empty()
                    }
                    "og:image:width" => self.image_width = raw.parse().ok(),
                    "og:image:height" => self.image_height = raw.parse().ok(),
                    _ => {}
                }
                self.doc.head.image_size = self
                    .image_width
                    .zip(self.image_height)
                    .filter(|&(w, h)| w > 0 && h > 0);
            }
            _ => (),
        }
    }

    fn publication_meta(&mut self, n: &NodeRef, attr: &str) {
        let field = n
            .attr("itemprop")
            .or_else(|| n.attr("property"))
            .unwrap_or_default();
        let published = field.eq_ignore_ascii_case("datePublished")
            || field.eq_ignore_ascii_case("article:published_time");
        let modified = field.eq_ignore_ascii_case("dateModified")
            || field.eq_ignore_ascii_case("article:modified_time");
        if !(published && self.doc.head.published.is_none()
            || modified && self.doc.head.modified.is_none())
            || n.clipped(attr)
        {
            return;
        }
        let Some(raw) = n.attr(attr).filter(|s| s.len() <= 80) else {
            return;
        };
        let text = self.head_text(raw, 80.min(self.limits.node_text_bytes as usize));
        if text.len() == raw.len() {
            let value = crate::shown(&text, 80);
            if published {
                self.doc.head.published = value;
            } else {
                self.doc.head.modified = value;
            }
        }
    }

    /// An address the head names, resolved without touching the page's
    /// truncation or text budget: HTTPS only, never clipped, never data.
    fn head_address(&self, node: &NodeRef, attr: &str, base: &Url) -> Option<Url> {
        let raw = node.attr(attr)?.trim();
        if node.clipped(attr) || raw.is_empty() || raw.len() > self.limits.url_bytes as usize {
            return None;
        }
        let url = base.join(raw).ok()?;
        (url.scheme() == "https"
            && check_url(&url, self.limits.url_bytes as usize).is_ok()
            && (!self.limits.article_content || crate::destinations::target_key(&url).is_some()))
        .then_some(url)
    }

    fn head_icon(&mut self, node: &NodeRef, base: &Url, touch: bool) {
        let svg = node
            .attr("type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("image/svg+xml"))
            || node.attr("href").is_some_and(|href| {
                href.split(['?', '#'])
                    .next()
                    .is_some_and(|path| path.trim().to_ascii_lowercase().ends_with(".svg"))
            });
        let side = icon_size(node, touch);
        let rank = (touch, side);
        if svg || self.icon_rank.is_some_and(|held| held >= rank) {
            return;
        }
        if let Some(url) = self.head_address(node, "href", base) {
            self.icon_rank = Some(rank);
            self.doc.head.icon = Some(url);
        }
    }

    fn head_image(&mut self, node: &NodeRef, base: &Url) {
        let named = |attr: &str, names: &[&str]| {
            node.attr(attr)
                .is_some_and(|value| names.iter().any(|name| value.eq_ignore_ascii_case(name)))
        };
        let og = named("property", &["og:image", "og:image:url"]);
        let twitter = named("name", &["twitter:image", "twitter:image:src"])
            || named("property", &["twitter:image"]);
        if og {
            self.head_image_candidate(node, "content", base, 4);
        } else if named("property", &["og:image:secure_url"]) {
            self.head_image_candidate(node, "content", base, 3);
        } else if twitter {
            self.head_image_candidate(node, "content", base, 2);
        }
    }

    fn head_image_candidate(&mut self, node: &NodeRef, attr: &str, base: &Url, rank: u8) {
        if rank <= self.image_rank {
            return;
        }
        if let Some(url) = self.head_address(node, attr, base) {
            self.image_rank = rank;
            self.doc.head.social_image = rank >= 2;
            self.doc.head.image = Some(url);
        }
    }

    fn append(&mut self, at: usize, raw: &str, verbatim: bool, gap: bool) {
        let node = &self.doc.nodes[at];
        let room = self.limits.node_text_bytes as usize
            - node.language.as_deref().map_or(0, str::len)
            - node.link_language.as_deref().map_or(0, str::len)
            - node.text.len()
            - node.name.len()
            - node.element_id.as_deref().map_or(0, str::len);
        let separator = !verbatim
            && gap
            && !node.text.is_empty()
            && (!self.limits.article_content
                || raw
                    .chars()
                    .next()
                    .is_some_and(|c| prose_space(&node.text, c)));
        let cap = room.min(self.limits.text_bytes as usize - self.text_bytes);
        let extra = usize::from(separator);
        let end = raw.floor_char_boundary(cap.saturating_sub(extra));
        if end < raw.len() {
            self.record_text_truncation(room);
        }
        if end > 0 {
            self.text_bytes += extra + end;
            let dest = &mut self.doc.nodes[at].text;
            if separator {
                dest.push(' ');
            }
            dest.push_str(&raw[..end]);
        }
    }

    fn words(&mut self, chars: impl Iterator<Item = char>) -> String {
        self.words_with_room(chars, self.limits.node_text_bytes as usize)
    }

    fn words_with_room(&mut self, chars: impl Iterator<Item = char>, room: usize) -> String {
        let mut out = String::new();
        let cap = room.min(self.limits.text_bytes as usize - self.text_bytes);
        let mut gap = false;
        for c in chars {
            if c.is_control() || c.is_whitespace() {
                gap = !out.is_empty();
                continue;
            }
            gap &= !self.limits.article_content || prose_space(&out, c);
            if out.len() + usize::from(gap) + c.len_utf8() > cap {
                self.record_text_truncation(room);
                break;
            }
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
        }
        out
    }

    fn capture_text(
        &mut self,
        parent: Option<usize>,
        raw: &str,
        verbatim: bool,
        level: usize,
        style: Style,
    ) -> Result<(), DocError> {
        let mut ancestor = parent;
        let space = |c: char| c.is_control() || c.is_whitespace();
        let words = if verbatim {
            Cow::Borrowed(raw)
        } else {
            Cow::Owned(self.words(raw.chars().filter(|&c| crate::visible_char(c))))
        };
        if words.is_empty() {
            self.gap |= !raw.is_empty();
            return Ok(());
        }
        let gap = std::mem::replace(&mut self.gap, raw.ends_with(space)) || raw.starts_with(space);
        let mut captured = false;
        let mut inline = false;
        let mut prose = false;
        let mut heading = false;
        let mut inside_list_or_code = false;
        while let Some(at) = ancestor {
            let n = &self.doc.nodes[at];
            ancestor = n.parent_index();
            let takes_prose = matches!(
                n.role,
                Role::Paragraph
                    | Role::Term
                    | Role::Definition
                    | Role::ListItem
                    | Role::Document
                    | Role::Cell
                    | Role::CellHeader
                    | Role::CodeBlock
            );
            if n.role == Role::ListItem && !inside_list_or_code
                || n.role == Role::Text && !inline
                || matches!(
                    n.role,
                    Role::Term | Role::Definition | Role::Cell | Role::CellHeader
                )
                || !prose && takes_prose && !(heading && n.role == Role::Document)
                || matches!(
                    n.role,
                    Role::Heading { level: _ } | Role::Link | Role::Button
                )
            {
                captured = true;
                let first_link_run = n.role == Role::Link && n.text.is_empty();
                let before = n.text.len();
                let styled = self.limits.reading_runs
                    && matches!(n.role, Role::Paragraph | Role::ListItem | Role::Document);
                self.append(at, &words, verbatim, gap);
                if styled && self.doc.nodes[at].text.len() > before {
                    let end = self.doc.nodes[at].text.len();
                    let runs = self.doc.spans.entry(at).or_default();
                    if let Some(last) = runs.last_mut().filter(|(_, held)| *held == style) {
                        last.0 = end;
                    } else if runs.len() < 400 {
                        runs.push((end, style));
                    } else {
                        self.mark_truncated();
                    }
                }
                if first_link_run {
                    self.doc.nodes[at].link_prefix_bytes = self.doc.nodes[at].text.len();
                }
            }
            inside_list_or_code |= matches!(
                self.doc.nodes[at].role,
                Role::ListItem | Role::CodeBlock | Role::Table
            );
            inline |= self.doc.nodes[at].role == Role::Text;
            prose |= takes_prose;
            heading |=
                self.limits.reading_runs && matches!(self.doc.nodes[at].role, Role::Heading { .. });
            let marks = self.doc.nodes[at].marks;
            if marks.has(Marks::BYLINE)
                || marks.has(Marks::ANCILLARY)
                || excluded(marks)
                || self.limits.article_content
                    && matches!(
                        self.doc.nodes[at].role,
                        Role::Dialog
                            | Role::Landmark {
                                landmark: Some(
                                    Landmark::Form
                                        | Landmark::Banner
                                        | Landmark::Navigation
                                        | Landmark::Contentinfo
                                        | Landmark::Complementary
                                        | Landmark::Search
                                )
                            }
                    )
            {
                break;
            }
        }
        if !captured {
            let excluded = self.lift_exclusions(parent, level);
            let (parent, _) = self.fit_parent(parent, level);
            let mut node = Node::new(Role::Text, parent.map(|i| i as u32));
            node.marks.insert(excluded);
            match self.push(node) {
                Ok(at) => self.append(at as usize, &words, verbatim, gap),
                Err(DocError::Nodes) => self.record_truncation(Truncation::Nodes),
                Err(DocError::Depth) => self.record_truncation(Truncation::Depth),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn lift_exclusions(&self, parent: Option<usize>, level: usize) -> Marks {
        let mut excluded = Marks::default();
        if level >= self.limits.depth as usize
            && let Some(at) = parent
        {
            for mark in [
                Marks::ANCILLARY,
                Marks::GENERATED,
                Marks::SPONSORED,
                Marks::BYLINE,
            ] {
                if self.doc.nodes[at].marks.has(mark) {
                    excluded.insert(mark);
                }
            }
        }
        excluded
    }

    fn fit_parent(&mut self, parent: Option<usize>, level: usize) -> (Option<usize>, usize) {
        if level >= self.limits.depth as usize {
            self.record_truncation(Truncation::Depth);
            (
                parent.and_then(|at| self.doc.nodes[at].parent_index()),
                level.saturating_sub(1),
            )
        } else {
            (parent, level)
        }
    }

    fn disclosure_links(&mut self, button: NodeRef<'_>, base: &Url, index: usize) {
        let Some(id) = button
            .attr("aria-controls")
            .filter(|s| !s.is_empty() && !button.clipped("aria-controls"))
        else {
            return;
        };
        let Some(panel) =
            std::iter::successors(button.sibling(), |n| n.sibling()).find(|n| !n.is_text())
        else {
            return;
        };
        if panel.attr("id") != Some(id)
            || panel.clipped("id")
            || panel.hidden_by_lift()
            || !disclosure_content(&panel)
            || classify(&panel, panel.tag(), false).is_some_and(Role::outside_menu)
            || panel.has_attr("hidden")
            || !aria_hidden(&panel)
            || !crate::visible(&self.doc.nodes, index)
            || !super::super::ancestors(&self.doc.nodes, index).any(|a| {
                matches!(
                    self.doc.nodes[a].role,
                    Role::Landmark {
                        landmark: Some(Landmark::Navigation)
                    }
                )
            })
        {
            return;
        }
        // Collapsed panel links belong to the control. Its hidden text never enters the document.
        if panel.loss() {
            self.mark_truncated();
        }
        let mut links = Vec::new();
        let mut pending: Vec<_> = panel.children().next().into_iter().collect();
        while let Some(n) = pending.pop() {
            pending.extend(n.sibling());
            if n.is_text() || hidden(&n) || !disclosure_content(&n) {
                continue;
            }
            if n.loss() {
                self.mark_truncated();
            }
            let role = classify(&n, n.tag(), false);
            if role.is_some_and(Role::outside_menu) {
                continue;
            }
            pending.extend(n.children().next());
            if role != Some(Role::Link) || ancillary(&n, || false) {
                continue;
            }
            let Some(url) = self.resolve(&n, "href", base) else {
                continue;
            };
            let size = url.as_str().len();
            if size > self.limits.text_bytes as usize - self.text_bytes {
                self.record_truncation(Truncation::TextBytes);
                break;
            }
            self.text_bytes += size;
            let name = self.words(
                n.attr("aria-label")
                    .unwrap_or_default()
                    .chars()
                    .filter(|&c| crate::visible_char(c)),
            );
            self.text_bytes += name.len();
            let room = self.limits.node_text_bytes as usize - name.len();
            let text = self.words_with_room(
                disclosure_text(n)
                    .flat_map(str::chars)
                    .filter(|&c| crate::visible_char(c)),
                room,
            );
            self.text_bytes += text.len();
            let room = (room - text.len()).min(self.limits.text_bytes as usize - self.text_bytes);
            let language = link_language(&n)
                .filter(|s| s.len() <= room)
                .map(str::to_ascii_lowercase);
            self.text_bytes += language.as_deref().map_or(0, str::len);
            links.push(MenuLink {
                url,
                name,
                text,
                language,
                action: marked_action(&n),
            });
        }
        if !links.is_empty() {
            self.doc.menu_links.insert(index, links);
        }
    }

    fn walk(&mut self, body: NodeRef<'_>, base: &Url) -> Result<(), DocError> {
        let mut pending = vec![Some((body, None::<usize>, 0, false, Style::default()))];
        while let Some(step) = pending.pop() {
            let Some((n, parent, level, verbatim, mut style)) = step else {
                self.gap = true;
                continue;
            };
            if let Some(next) = n.sibling() {
                pending.push(Some((next, parent, level, verbatim, style)));
            }
            if n.is_text() {
                if !excluded(n.lifted_marks())
                    || parent.is_some_and(|at| excluded(self.doc.nodes[at].marks))
                {
                    self.capture_text(parent, n.text(), verbatim, level, style)?;
                }
                continue;
            }
            let formatting = FORMATTING_TAGS.contains(&n.tag());
            self.gap |= !formatting;
            if self.doc.nodes.len() >= self.limits.nodes as usize {
                self.record_truncation(Truncation::Nodes);
                continue;
            }
            if self.limits.depth == 0 {
                self.record_truncation(Truncation::Depth);
                continue;
            }
            if self.limits.article_content && chrome(&n) {
                continue;
            }
            if tag_is(&n, "script")
                && !hidden(&n)
                && !excluded(marks(&n))
                && !excluded(n.lifted_marks())
                && parent.is_none_or(|p| crate::visible(&self.doc.nodes, p))
                && n.attr("type")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/ld+json"))
            {
                let body_loss = std::mem::take(&mut self.doc.truncated);
                self.head_element(&n, base);
                self.doc.head.truncated |= std::mem::replace(&mut self.doc.truncated, body_loss);
                continue;
            }
            if hidden(&n) || omitted_tag(n.tag()) {
                continue;
            }
            let mut node_marks = marks(&n);
            node_marks.insert(n.lifted_marks());
            if matches!(n.tag(), "meta" | "time")
                && !excluded(node_marks)
                && parent.is_none_or(|p| crate::visible(&self.doc.nodes, p))
            {
                self.publication_meta(
                    &n,
                    if n.tag() == "time" {
                        "datetime"
                    } else {
                        "content"
                    },
                );
            }
            if verbatim && tag_is(&n, "br") && !excluded(node_marks) {
                self.capture_text(parent, "\n", true, level, style)?;
            }
            if n.loss() {
                self.mark_truncated()
            }
            let in_sink = std::iter::successors(parent, |&at| self.doc.nodes[at].parent_index())
                .any(|at| {
                    matches!(
                        self.doc.nodes[at].role,
                        Role::Heading { level: _ }
                            | Role::Link
                            | Role::Button
                            | Role::Paragraph
                            | Role::Term
                            | Role::Definition
                            | Role::ListItem
                            | Role::Document
                            | Role::CodeBlock
                    )
                });
            let ancillary = ancillary(&n, || {
                std::iter::successors(parent, |&at| self.doc.nodes[at].parent_index())
                    .any(|at| self.doc.nodes[at].role == Role::Link)
            });
            let mut role = if ancillary {
                Some(Role::Group)
            } else if tag_is(&n, "code") && in_sink && !verbatim {
                Some(Role::Text)
            } else {
                match classify(&n, n.tag(), in_sink) {
                    Some(Role::CodeBlock) if verbatim => excluded(node_marks).then_some(Role::Text),
                    role => role.or_else(|| excluded(node_marks).then_some(Role::Group)),
                }
            };
            if self.limits.reading_runs
                && matches!(
                    role,
                    None | Some(
                        Role::Group
                            | Role::Paragraph
                            | Role::Link
                            | Role::Text
                            | Role::List
                            | Role::ListItem
                    )
                )
                && byline(&n)
                && !std::iter::successors(parent, |&at| self.doc.nodes[at].parent_index()).any(
                    |at| {
                        let node = &self.doc.nodes[at];
                        node.marks.has(Marks::BYLINE)
                            || matches!(n.tag(), "a" | "span")
                                && matches!(node.role, Role::Paragraph | Role::Heading { .. })
                    },
                )
            {
                node_marks.insert(Marks::BYLINE);
                role = Some(Role::Paragraph);
            }
            let (parent, level) = if let Some(role) = role {
                let lifted = self.lift_exclusions(parent, level);
                let (parent, level) = self.fit_parent(parent, level);
                let mut node = Node::new(role, parent.map(|i| i as u32));
                node.marks = node_marks;
                node.marks.insert(lifted);
                if tag_is(&n, "p") {
                    node.marks.insert(Marks::PROSE);
                }
                if ancillary {
                    node.marks.insert(Marks::ANCILLARY);
                }
                if role == Role::Link {
                    if marked_action(&n) {
                        node.marks.insert(Marks::ACTION);
                    }
                    node.destination = self.resolve(&n, "href", base);
                }
                if role == Role::Image {
                    if self.limits.article_content {
                        let (source, large) = picture::image(self, &n, base);
                        node.image_source = source;
                        if large {
                            node.marks.insert(Marks::LARGE_IMAGE);
                        }
                    } else {
                        node.image_source = self.resolve(&n, "src", base);
                    }
                }
                let name = n
                    .attr("aria-label")
                    .filter(|v| !v.is_empty())
                    .or_else(|| (role == Role::Image).then(|| n.attr("alt")).flatten());
                if let Some(name) = name {
                    node.name = self.words(name.chars());
                }
                if let Some(id) = n.attr("id") {
                    let room = self.limits.node_text_bytes as usize;
                    if n.clipped("id") {
                        self.mark_truncated();
                    } else if id.len() + node.name.len()
                        > room.min(self.limits.text_bytes as usize - self.text_bytes)
                    {
                        self.record_text_truncation(room);
                    } else {
                        node.element_id = Some(id.to_string());
                    }
                }
                if role == Role::CodeBlock {
                    let class = n.attr("class").into_iter().chain(
                        n.children()
                            .filter(|c| {
                                tag_is(c, "code")
                                    && !hidden(c)
                                    && !excluded(marks(c))
                                    && !excluded(c.lifted_marks())
                            })
                            .filter_map(|c| c.attr("class")),
                    );
                    let language = class
                        .flat_map(str::split_ascii_whitespace)
                        .find_map(|s| {
                            s.strip_prefix("language-")
                                .or_else(|| s.strip_prefix("lang-"))
                        })
                        .filter(|s| valid_language(s));
                    let room = (self.limits.node_text_bytes as usize)
                        .min(self.limits.text_bytes as usize - self.text_bytes)
                        - node.name.len()
                        - node.element_id.as_deref().map_or(0, str::len);
                    node.language = language.filter(|s| s.len() <= room).map(str::to_owned);
                }
                if role == Role::Link {
                    let room = (self.limits.node_text_bytes as usize)
                        .min(self.limits.text_bytes as usize - self.text_bytes)
                        - node.name.len()
                        - node.element_id.as_deref().map_or(0, str::len);
                    node.link_language = link_language(&n)
                        .filter(|s| s.len() <= room)
                        .map(str::to_ascii_lowercase);
                    if node
                        .destination
                        .as_ref()
                        .and_then(Url::domain)
                        .and_then(|h| h.split_once('.'))
                        .zip(node.link_language.as_deref())
                        .is_some_and(|((prefix, _), lang)| {
                            prefix.len() == 2 && prefix.eq_ignore_ascii_case(lang)
                        })
                    {
                        node.marks.insert(Marks::LANGUAGE_HOST);
                    }
                }
                match n.tag() {
                    "ol" => node.marks.insert(Marks::ORDERED),
                    "blockquote" => node.marks.insert(Marks::QUOTE),
                    "hr" => node.marks.insert(Marks::RULE),
                    "figcaption" => node.marks.insert(Marks::CAPTION),
                    _ => {}
                }
                let index = self.push(node)? as usize;
                if role == Role::Link
                    && self.limits == DocLimits::RESULTS
                    && self.doc.result_brands.len() < crate::results::MAX_RESULTS
                {
                    let site = n
                        .attr("data-result-site")
                        .and_then(|s| crate::shown(s, 100));
                    use crate::results::ResultIcon;
                    let icon = match n.attr("data-result-icon") {
                        None | Some("") => ResultIcon::Missing,
                        Some(src) if !n.clipped("data-result-icon") => base
                            .join(src)
                            .ok()
                            .map(|url| ResultIcon::Source(std::sync::Arc::new(url)))
                            .unwrap_or(ResultIcon::Unavailable),
                        _ => ResultIcon::Unavailable,
                    };
                    let fact = |key, limit| {
                        n.attr(key)
                            .filter(|_| !n.clipped(key))
                            .and_then(|s| crate::shown(s, limit))
                    };
                    let direct = n
                        .attr("data-result-direct")
                        .filter(|_| !n.clipped("data-result-direct"))
                        .and_then(|s| Url::parse(s).ok())
                        .filter(|u| u.scheme() == "https");
                    // These hold addresses and "8/10" among other things.
                    // Whoever reads them takes only what has a known form.
                    let line = |key, limit| {
                        n.attr(key)
                            .filter(|_| !n.clipped(key))
                            .map(|s| crate::line(s, limit))
                            .filter(|s| !s.is_empty())
                    };
                    let shown_address = line("data-result-address", 240);
                    let duration = fact("data-result-duration", 12);
                    let age = fact("data-result-age", 64);
                    let views = fact("data-result-views", 48);
                    let size = fact("data-result-size", 12)
                        .and_then(|s| {
                            let (w, h) = s.split_once('x')?;
                            Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
                        })
                        .filter(|(w, h)| (1..=100_000).contains(w) && (1..=100_000).contains(h));
                    let clip = fact("data-result-clip", 64).and_then(|s| {
                        let mut parts = s.split(',');
                        let mut rect = [0; 6];
                        for n in &mut rect {
                            *n = parts.next()?.parse().ok()?;
                        }
                        parts.next().is_none().then_some(rect)
                    });
                    use crate::results::Row;
                    let row = match fact("data-result-kind", 8).as_deref() {
                        Some("story") => Row::Story,
                        Some("video") => Row::Video,
                        Some("post") => Row::Post,
                        _ => Row::Page,
                    };
                    let beside = line("data-result-line", 900);
                    let note = line("data-result-note", 900);
                    let still = n
                        .attr("data-result-still")
                        .filter(|_| !n.clipped("data-result-still"))
                        .map(std::sync::Arc::from);
                    if row != Row::Page
                        || beside.is_some()
                        || note.is_some()
                        || still.is_some()
                        || views.is_some()
                        || size.is_some()
                        || clip.is_some()
                        || direct.is_some()
                        || shown_address.is_some()
                        || site.is_some()
                        || icon != ResultIcon::Missing
                        || duration.is_some()
                        || age.is_some()
                    {
                        self.doc.result_brands.insert(
                            index,
                            crate::results::ResultBrand {
                                views,
                                size,
                                clip,
                                site,
                                shown_address,
                                direct,
                                icon,
                                duration,
                                age,
                                row,
                                beside,
                                note,
                                still,
                            },
                        );
                    }
                }
                if self.limits.reading_runs
                    && role == Role::Image
                    && let Some(ratio) = n
                        .attr("width")
                        .and_then(|s| s.parse::<u32>().ok())
                        .zip(n.attr("height").and_then(|s| s.parse::<u32>().ok()))
                        .and_then(|(w, h)| w.checked_mul(1000)?.checked_div(h))
                        .and_then(|r| u16::try_from(r).ok())
                        .filter(|&r| r > 0)
                {
                    self.doc.image_ratios.insert(index, ratio);
                }
                if role == Role::Link {
                    style.link = Some(index);
                }
                if matches!(role, Role::Button | Role::Link) {
                    self.disclosure_links(n, base, index);
                }
                (Some(index), level + 1)
            } else {
                (parent, level)
            };
            if let Some(child) = n.children().next() {
                if !formatting {
                    pending.push(None);
                }
                style.strong |= matches!(n.tag(), "strong" | "b");
                style.emphasis |= matches!(n.tag(), "em" | "i");
                style.code |= n.tag() == "code";
                pending.push(Some((
                    child,
                    parent,
                    level,
                    verbatim || role == Some(Role::CodeBlock),
                    style,
                )));
            }
        }
        Ok(())
    }
}

fn marks(n: &NodeRef) -> Marks {
    let mut marks = Marks::default();
    if ["data-layout", "data-type", "data-testid"]
        .iter()
        .any(|attr| n.attr(attr).is_some_and(|v| v.eq_ignore_ascii_case("ad")))
        || n.attr("rel").is_some_and(|v| {
            v.split_ascii_whitespace()
                .any(|w| w.eq_ignore_ascii_case("sponsored"))
        })
        || n.attr("class")
            .is_some_and(|v| v.split_ascii_whitespace().any(|w| w == "b_ad"))
    {
        marks.insert(Marks::SPONSORED);
    }
    for attr in [
        "itemprop",
        "itemtype",
        "aria-label",
        "data-testid",
        "data-type",
        "class",
        "id",
    ] {
        if let Some(value) = n.attr(attr) {
            if let Some(mark) = Marks::from_label(value) {
                marks.insert(mark);
            }
            if matches!(attr, "class" | "itemprop" | "itemtype") {
                for token in value.split_ascii_whitespace() {
                    if let Some(mark) = Marks::from_label(token) {
                        marks.insert(mark);
                    }
                }
            }
        }
    }
    marks
}

fn link_language<'a>(n: &NodeRef<'a>) -> Option<&'a str> {
    ["hreflang", "lang"].into_iter().find_map(|attr| {
        n.attr(attr).filter(|s| {
            !n.clipped(attr)
                && s.len() <= MAX_LANGUAGE_BYTES
                && s.split('-')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
        })
    })
}

fn classify(n: &NodeRef, tag: &str, in_sink: bool) -> Option<Role> {
    use super::Landmark as L;
    use Role::*;
    if let Some(raw) = n.attr("role") {
        for token in raw.to_ascii_lowercase().split_ascii_whitespace() {
            return Some(match token {
                "none" | "presentation" => return None,
                "group" | "figure" => Group,
                "document" | "article" => Document,
                "term" => Term,
                "definition" => Definition,
                "heading" => Heading {
                    level: Some(
                        n.attr("aria-level")
                            .and_then(|v| v.parse().ok())
                            .filter(|v| (1..=6).contains(v))
                            .unwrap_or(2),
                    ),
                },
                "main" => Landmark {
                    landmark: Some(L::Main),
                },
                "navigation" => Landmark {
                    landmark: Some(L::Navigation),
                },
                "banner" => Landmark {
                    landmark: Some(L::Banner),
                },
                "contentinfo" => Landmark {
                    landmark: Some(L::Contentinfo),
                },
                "form" => Landmark {
                    landmark: Some(L::Form),
                },
                "complementary" => Landmark {
                    landmark: Some(L::Complementary),
                },
                "region" => Landmark {
                    landmark: Some(L::Region),
                },
                "search" => Landmark {
                    landmark: Some(L::Search),
                },
                "paragraph" => Paragraph,
                "link" => Link,
                "button" if tag == "a" && n.has_attr("href") => Link,
                "button" => Button,
                "dialog" | "alertdialog" => Dialog,
                "list" | "feed" => List,
                "listitem" => ListItem,
                "img" => Image,
                "table" | "grid" => Table,
                "row" => Row,
                "cell" | "gridcell" => Cell,
                "rowheader" | "columnheader" => CellHeader,
                "textbox" => Textbox,
                "searchbox" => Searchbox,
                "checkbox" => Checkbox,
                "radio" => Radio,
                "combobox" => Combobox,
                "listbox" => Listbox,
                "option" => Role::Option,
                "spinbutton" => Spinbutton,
                "slider" => Slider,
                "tab" => Tab,
                "menuitem" if tag == "a" && n.has_attr("href") => Link,
                "menuitem" => MenuItem,
                "progressbar" => Progress,
                "status" | "alert" => Status,
                _ => continue,
            });
        }
    }
    Some(match tag {
        "span" | "small"
            if n.children()
                .any(|child| child.is_text() && !child.text().trim().is_empty()) =>
        {
            Text
        }
        "body" | "div"
            if !in_sink
                && n.children()
                    .take(GENERIC_TEXT_CHILDREN)
                    .any(|c| c.is_text() && !c.text().trim().is_empty()) =>
        {
            Paragraph
        }
        "body" | "div" | "fieldset" | "details" | "figure" | "hr" => Group,
        "article" => Document,
        "main" => Landmark {
            landmark: Some(L::Main),
        },
        "nav" => Landmark {
            landmark: Some(L::Navigation),
        },
        "header" => Landmark {
            landmark: Some(L::Banner),
        },
        "footer" => Landmark {
            landmark: Some(L::Contentinfo),
        },
        "aside" => Landmark {
            landmark: Some(L::Complementary),
        },
        "search" => Landmark {
            landmark: Some(L::Search),
        },
        "form" => Landmark {
            landmark: Some(L::Form),
        },
        "section"
            if ["aria-label", "aria-labelledby", "title"]
                .iter()
                .any(|k| n.has_attr(k)) =>
        {
            Landmark {
                landmark: Some(if tag == "section" { L::Region } else { L::Form }),
            }
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Heading {
            level: tag[1..].parse().ok(),
        },
        "p" | "blockquote" => Paragraph,
        "dl" => Group,
        "dt" => Term,
        "dd" => Definition,
        "pre" | "code" => CodeBlock,
        "a" if n.has_attr("href") => Link,
        "img" => Image,
        "button" | "summary" => Button,
        "input" => match n
            .attr("type")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "search" => Searchbox,
            "submit" | "button" | "reset" => Button,
            "checkbox" => Checkbox,
            "radio" => Radio,
            "password" => Password,
            "number" => Spinbutton,
            "range" => Slider,
            _ => Textbox,
        },
        "textarea" => Textbox,
        "select" => Combobox,
        "option" => Role::Option,
        "ul" | "ol" | "menu" => List,
        "li" => ListItem,
        "dialog" => Dialog,
        "table" => Table,
        "tr" => Row,
        "td" => Cell,
        "th" => CellHeader,
        "progress" => Progress,
        "iframe" => FrameBoundary,
        "section" => Group,
        _ if n.has_attr("itemprop") || marks(n) != Marks::default() => Group,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
pub use decode::MAX_CHARSET_LABEL_BYTES;

#[cfg(test)]
mod link_title_tests {
    use super::*;
    #[test]
    fn open_graph_title_uses_the_bounded_document_parser() {
        let url = Url::parse("https://example.com/").unwrap();
        let page = br#"<head><meta property="og:title" content="North &amp; South"></head>"#;
        let doc = Doc::from_html(&url, page, None, DocLimits::default()).unwrap();
        assert_eq!(doc.head().title, "North & South");
        let empty =
            br#"<head><meta property="og:title"><meta property="og:title" content=" "></head>"#;
        assert!(Doc::from_html(&url, empty, None, DocLimits::default())
            .unwrap()
            .head()
            .title
            .is_empty());
    }
}
