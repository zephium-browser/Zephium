use super::*;
use arena::NodeRef;
use std::borrow::Cow;
mod arena;
mod decode;
mod sink;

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
        if let Some(head) = root.children().find(|n| tag_is(n, "head") && !hidden(n)) {
            if let Some(element) = head
                .children()
                .find(|n| tag_is(n, "base") && !hidden(n) && n.has_attr("href"))
            {
                if let Some(url) = builder
                    .resolve(&element, "href", page)
                    .filter(|u| u.origin() == page.origin())
                {
                    base = url;
                }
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
            "meta" => self.head_image(node, base),
            _ => (),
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
        (url.scheme() == "https" && check_url(&url, self.limits.url_bytes as usize).is_ok())
            .then_some(url)
    }

    /// Keeps the best raster icon: a touch icon before a plain one, the
    /// first of each. Declared sizes are not among the attributes the
    /// bounded tree keeps, so they cannot rank.
    fn head_icon(&mut self, node: &NodeRef, base: &Url, touch: bool) {
        let svg = node
            .attr("type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("image/svg+xml"))
            || node.attr("href").is_some_and(|href| {
                href.split(['?', '#'])
                    .next()
                    .is_some_and(|path| path.trim().to_ascii_lowercase().ends_with(".svg"))
            });
        if svg || self.icon_rank.is_some_and(|held| held || !touch) {
            return;
        }
        if let Some(url) = self.head_address(node, "href", base) {
            self.icon_rank = Some(touch);
            self.doc.head.icon = Some(url);
        }
    }

    fn head_image(&mut self, node: &NodeRef, base: &Url) {
        let named = |attr: &str, names: &[&str]| {
            node.attr(attr)
                .is_some_and(|value| names.iter().any(|name| value.eq_ignore_ascii_case(name)))
        };
        let og = named(
            "property",
            &["og:image", "og:image:url", "og:image:secure_url"],
        );
        let twitter = named("name", &["twitter:image", "twitter:image:src"])
            || named("property", &["twitter:image"]);
        if og {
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
        let separator = !verbatim && gap && !node.text.is_empty();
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
    ) -> Result<(), DocError> {
        let mut ancestor = parent;
        let space = |c: char| c.is_control() || c.is_whitespace();
        let words = if verbatim {
            Cow::Borrowed(raw)
        } else {
            Cow::Owned(self.words(raw.chars()))
        };
        if words.is_empty() {
            self.gap |= !raw.is_empty();
            return Ok(());
        }
        let gap = std::mem::replace(&mut self.gap, raw.ends_with(space)) || raw.starts_with(space);
        let mut captured = false;
        let mut inline = false;
        let mut prose = false;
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
                || !prose && takes_prose
                || matches!(
                    n.role,
                    Role::Heading { level: _ } | Role::Link | Role::Button
                )
            {
                captured = true;
                let first_link_run = n.role == Role::Link && n.text.is_empty();
                self.append(at, &words, verbatim, gap);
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
            let marks = self.doc.nodes[at].marks;
            if marks.has(Marks::ANCILLARY) || excluded(marks) {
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
        if level >= self.limits.depth as usize {
            if let Some(at) = parent {
                for mark in [Marks::ANCILLARY, Marks::GENERATED, Marks::SPONSORED] {
                    if self.doc.nodes[at].marks.has(mark) {
                        excluded.insert(mark);
                    }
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
        let mut pending = vec![Some((body, None::<usize>, 0, false))];
        while let Some(step) = pending.pop() {
            let Some((n, parent, level, verbatim)) = step else {
                self.gap = true;
                continue;
            };
            if let Some(next) = n.sibling() {
                pending.push(Some((next, parent, level, verbatim)));
            }
            if n.is_text() {
                if !excluded(n.lifted_marks())
                    || parent.is_some_and(|at| excluded(self.doc.nodes[at].marks))
                {
                    self.capture_text(parent, n.text(), verbatim, level)?;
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
            if tag_is(&n, "script")
                && !hidden(&n)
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
            if verbatim && tag_is(&n, "br") && !excluded(node_marks) {
                self.capture_text(parent, "\n", true, level)?;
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
            let role = if ancillary {
                Some(Role::Group)
            } else if tag_is(&n, "code") && in_sink && !verbatim {
                Some(Role::Text)
            } else {
                match classify(&n, n.tag(), in_sink) {
                    Some(Role::CodeBlock) if verbatim => excluded(node_marks).then_some(Role::Text),
                    role => role.or_else(|| excluded(node_marks).then_some(Role::Group)),
                }
            };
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
                    node.image_source = self.resolve(&n, "src", base);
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
                let index = self.push(node)? as usize;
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
                pending.push(Some((
                    child,
                    parent,
                    level,
                    verbatim || role == Some(Role::CodeBlock),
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
        "body" | "div" | "fieldset" | "details" | "figure" => Group,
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
        "section" | "form"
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
