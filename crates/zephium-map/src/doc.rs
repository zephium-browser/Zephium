use crate::key::{check_url, KeyError, MAX_URL_BYTES};
use thiserror::Error;
use url::Url;

mod html;
pub use html::steps;
pub use html::watch_text;

pub const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ARENA_ELEMENTS: usize = 131_072;
pub const MAX_ARENA_DEPTH: usize = 128;
pub const MAX_ARENA_TEXT_BYTES: usize = 1024 * 1024;
pub const MAX_NODES: usize = 16_384;
pub const MAX_DEPTH: usize = 64;
pub const MAX_TEXT_BYTES: usize = 512 * 1024;
pub const MAX_NODE_TEXT_BYTES: usize = 8192;
pub const MAX_HEAD_ITEMS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DocLimits {
    pub reading_runs: bool,
    pub article_content: bool,
    /// The page's own records are read whole, however long they are.
    pub whole_records: bool,
    pub input_bytes: u32,
    pub arena_elements: u32,
    pub arena_depth: u32,
    pub arena_text_bytes: u32,
    pub nodes: u32,
    pub depth: u32,
    pub text_bytes: u32,
    pub node_text_bytes: u32,
    pub url_bytes: u32,
}
impl Default for DocLimits {
    fn default() -> Self {
        Self {
            reading_runs: false,
            article_content: false,
            whole_records: false,
            input_bytes: MAX_INPUT_BYTES as u32,
            arena_elements: MAX_ARENA_ELEMENTS as u32,
            arena_depth: MAX_ARENA_DEPTH as u32,
            arena_text_bytes: MAX_ARENA_TEXT_BYTES as u32,
            nodes: MAX_NODES as u32,
            depth: MAX_DEPTH as u32,
            text_bytes: MAX_TEXT_BYTES as u32,
            node_text_bytes: MAX_NODE_TEXT_BYTES as u32,
            url_bytes: MAX_URL_BYTES as u32,
        }
    }
}
impl DocLimits {
    pub const RESULTS: Self = Self {
        reading_runs: false,
        article_content: false,
        whole_records: false,
        input_bytes: 2 * 1024 * 1024,
        arena_elements: 64 * 1024,
        arena_depth: 96,
        arena_text_bytes: 512 * 1024,
        nodes: 8192,
        depth: 48,
        text_bytes: 192 * 1024,
        node_text_bytes: 4096,
        url_bytes: MAX_URL_BYTES as u32,
    };
    pub const SITE_PAGE: Self = Self {
        reading_runs: false,
        article_content: false,
        whole_records: false,
        input_bytes: 7 * 512 * 1024,
        arena_elements: 96 * 1024,
        arena_depth: 112,
        arena_text_bytes: 768 * 1024,
        nodes: 12 * 1024,
        depth: 56,
        text_bytes: 320 * 1024,
        node_text_bytes: 6144,
        url_bytes: MAX_URL_BYTES as u32,
    };
    pub const GLANCE: Self = Self {
        article_content: true,
        input_bytes: 384 * 1024,
        arena_elements: 32 * 1024,
        arena_text_bytes: 192 * 1024,
        nodes: 4 * 1024,
        text_bytes: 96 * 1024,
        node_text_bytes: 4 * 1024,
        ..Self::RESULTS
    };
    pub const ARTICLE: Self = Self {
        reading_runs: true,
        article_content: true,
        arena_elements: 80 * 1024,
        nodes: 10 * 1024,
        arena_text_bytes: 896 * 1024,
        text_bytes: 448 * 1024,
        node_text_bytes: 7168,
        ..Self::SITE_PAGE
    };

    pub const STEPS: Self = Self {
        reading_runs: false,
        whole_records: true,
        ..Self::ARTICLE
    };

    fn validate(self) -> Result<Self, DocError> {
        if self.input_bytes > MAX_INPUT_BYTES as u32
            || self.arena_elements > MAX_ARENA_ELEMENTS as u32
            || self.arena_depth > MAX_ARENA_DEPTH as u32
            || self.arena_text_bytes > MAX_ARENA_TEXT_BYTES as u32
            || self.nodes > MAX_NODES as u32
            || self.depth > MAX_DEPTH as u32
            || self.text_bytes > MAX_TEXT_BYTES as u32
            || self.node_text_bytes > MAX_NODE_TEXT_BYTES as u32
            || self.url_bytes > MAX_URL_BYTES as u32
        {
            Err(DocError::Limits)
        } else {
            Ok(self)
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DocError {
    #[error("limits exceed hard ceiling")]
    Limits,
    #[error("input exceeds parser budget")]
    Input,
    #[error("invalid document order or parent")]
    Parent,
    #[error("node count exceeds limit")]
    Nodes,
    #[error("depth exceeds limit")]
    Depth,
    #[error("text exceeds limit")]
    Text,
    #[error("invalid field for node role")]
    Role,
    #[error(transparent)]
    Url {
        #[from]
        error: KeyError,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    Main,
    Navigation,
    Banner,
    Contentinfo,
    Complementary,
    Search,
    Region,
    Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Document,
    Group,
    Landmark { landmark: Option<Landmark> },
    Heading { level: Option<u8> },
    Paragraph,
    Term,
    Definition,
    Text,
    CodeBlock,
    Link,
    Image,
    List,
    ListItem,
    Table,
    Row,
    Cell,
    CellHeader,
    Button,
    Textbox,
    Password,
    Searchbox,
    Checkbox,
    Radio,
    Combobox,
    Listbox,
    Option,
    Spinbutton,
    Slider,
    Tab,
    MenuItem,
    Dialog,
    Progress,
    Status,
    FrameBoundary,
}

impl Role {
    pub(crate) fn outside_menu(self) -> bool {
        matches!(
            self,
            Self::Document
                | Self::Landmark {
                    landmark: Some(
                        Landmark::Main | Landmark::Complementary | Landmark::Contentinfo
                    )
                }
        )
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks(u16);
impl Marks {
    pub const SPONSORED: Self = Self(1);
    pub const ACCEPTED: Self = Self(2);
    pub const SUGGESTED: Self = Self(4);
    pub const GENERATED: Self = Self(8);
    pub const FEATURED: Self = Self(16);
    pub const WIDGET: Self = Self(32);
    pub(crate) const ORDERED: Self = Self(1 << 10);
    pub(crate) const QUOTE: Self = Self(1 << 11);
    pub(crate) const RULE: Self = Self(1 << 12);
    pub(crate) const BYLINE: Self = Self(1 << 15);
    pub(crate) const LARGE_IMAGE: Self = Self(1 << 14);
    pub(crate) const CAPTION: Self = Self(1 << 13);
    pub(crate) const ANCILLARY: Self = Self(64);
    pub(crate) const LANGUAGE_HOST: Self = Self(512);
    pub(crate) const ACTION: Self = Self(256);
    pub(crate) const PROSE: Self = Self(128);
    pub fn has(self, mark: Self) -> bool {
        self.0 & mark.0 != 0
    }
    pub fn insert(&mut self, mark: Self) {
        self.0 |= mark.0;
    }
}
pub struct Node {
    pub role: Role,
    pub parent: Option<u32>,
    pub name: String,
    pub(crate) link_prefix_bytes: usize,
    pub text: String,
    pub destination: Option<Url>,
    pub image_source: Option<Url>,
    pub hidden: bool,
    pub marks: Marks,
    pub language: Option<String>,
    pub(crate) link_language: Option<String>,
    pub element_id: Option<String>,
    pub element_id_cleaned: bool,
}
impl Node {
    pub(crate) fn parent_index(&self) -> Option<usize> {
        self.parent.map(|i| i as usize)
    }
    pub(crate) fn selector_id(&self) -> Option<&str> {
        self.element_id
            .as_deref()
            .filter(|_| !self.element_id_cleaned)
    }
    pub fn accessible_name(&self) -> &str {
        if self.name.is_empty()
            && matches!(
                self.role,
                Role::Heading { level: _ } | Role::Link | Role::Button
            )
        {
            &self.text
        } else {
            &self.name
        }
    }
    pub fn new(role: Role, parent: Option<u32>) -> Self {
        Self {
            role,
            parent,
            name: String::new(),
            link_prefix_bytes: 0,
            text: String::new(),
            destination: None,
            image_source: None,
            hidden: false,
            marks: Marks::default(),
            language: None,
            link_language: None,
            element_id: None,
            element_id_cleaned: false,
        }
    }
}

#[derive(Default)]
pub struct Head {
    pub description: Option<String>,
    pub kind: Option<String>,
    pub published: Option<String>,
    pub(crate) modified: Option<String>,
    pub image_size: Option<(u32, u32)>,
    pub(crate) social_image: bool,
    pub video: bool,
    pub language: Option<String>,
    pub truncated: bool,
    pub title: String,
    pub canonical: Option<Url>,
    pub site_name: String,
    pub application_name: String,
    pub alternates: Vec<Alternate>,
    pub linked_data: Vec<String>,
    /// The best raster icon the head links, over HTTPS.
    pub icon: Option<Url>,
    /// The page's `og:image`, `twitter:image`, or `image_src`, over HTTPS.
    pub image: Option<Url>,
}
pub struct Alternate {
    pub url: Url,
    pub media_type: String,
    pub language: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truncation {
    Snapshot,
    SourceBytes,
    InputBytes,
    ArenaElements,
    ArenaDepth,
    ArenaTextBytes,
    ArenaAttributes,
    ArenaTextRuns,
    ArenaTree,
    PendingText,
    UnfinishedToken,
    LiveHandles,
    LiveMarkup,
    Nodes,
    Depth,
    TextBytes,
    NodeTextBytes,
    UrlBytes,
    AttributeBytes,
    HeadItems,
}

impl Truncation {
    pub const ALL: [Self; 20] = [
        Self::Snapshot,
        Self::SourceBytes,
        Self::InputBytes,
        Self::ArenaElements,
        Self::ArenaDepth,
        Self::ArenaTextBytes,
        Self::ArenaAttributes,
        Self::ArenaTextRuns,
        Self::ArenaTree,
        Self::PendingText,
        Self::UnfinishedToken,
        Self::LiveHandles,
        Self::LiveMarkup,
        Self::Nodes,
        Self::Depth,
        Self::TextBytes,
        Self::NodeTextBytes,
        Self::UrlBytes,
        Self::AttributeBytes,
        Self::HeadItems,
    ];

    pub const fn class(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::SourceBytes => "source_bytes",
            Self::InputBytes => "input_bytes",
            Self::ArenaElements => "arena_elements",
            Self::ArenaDepth => "arena_depth",
            Self::ArenaTextBytes => "arena_text_bytes",
            Self::ArenaAttributes => "arena_attributes",
            Self::ArenaTextRuns => "arena_text_runs",
            Self::ArenaTree => "arena_tree",
            Self::PendingText => "pending_text",
            Self::UnfinishedToken => "unfinished_token",
            Self::LiveHandles => "live_handles",
            Self::LiveMarkup => "live_markup",
            Self::Nodes => "nodes",
            Self::Depth => "depth",
            Self::TextBytes => "text_bytes",
            Self::NodeTextBytes => "node_text_bytes",
            Self::UrlBytes => "url_bytes",
            Self::AttributeBytes => "attribute_bytes",
            Self::HeadItems => "head_items",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Truncations(u32);

impl Truncations {
    pub fn insert(&mut self, reason: Truncation) {
        self.0 |= 1 << reason as u32;
    }

    pub fn merge(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn contains(self, reason: Truncation) -> bool {
        self.0 & (1 << reason as u32) != 0
    }

    pub fn iter(self) -> impl Iterator<Item = Truncation> {
        Truncation::ALL
            .into_iter()
            .filter(move |reason| self.contains(*reason))
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
    pub link: Option<usize>,
}

pub struct Doc {
    pub(crate) result_brands: std::collections::BTreeMap<usize, crate::results::ResultBrand>,
    pub(crate) spans: std::collections::BTreeMap<usize, Vec<(usize, Style)>>,
    pub(crate) image_ratios: std::collections::BTreeMap<usize, u16>,
    page: Url,
    pub(crate) menu_links: std::collections::BTreeMap<usize, Vec<MenuLink>>,
    nodes: Vec<Node>,
    head: Head,
    truncated: bool,
    truncations: Truncations,
}
pub(crate) struct MenuLink {
    pub url: Url,
    pub name: String,
    pub text: String,
    pub language: Option<String>,
    pub action: bool,
}
impl Doc {
    pub fn page(&self) -> &Url {
        &self.page
    }
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn head(&self) -> &Head {
        &self.head
    }
    pub fn truncated(&self) -> bool {
        self.head.truncated || self.body_truncated()
    }
    pub fn body_truncated(&self) -> bool {
        self.truncated
    }
    pub fn truncations(&self) -> Truncations {
        self.truncations
    }
    pub fn record_body_truncation(&mut self, reason: Truncation) {
        self.truncated = true;
        self.truncations.insert(reason);
    }
}

pub struct DocBuilder {
    doc: Doc,
    limits: DocLimits,
    text_bytes: usize,
    path: Vec<usize>,
    gap: bool,
    icon_rank: Option<(bool, u32)>,
    image_rank: u8,
    image_width: Option<u32>,
    image_height: Option<u32>,
    meta_description: bool,
}
impl DocBuilder {
    pub fn new(page: &Url, limits: DocLimits) -> Result<Self, DocError> {
        let limits = limits.validate()?;
        check_url(page, limits.url_bytes as usize)?;
        Ok(Self {
            doc: Doc {
                page: page.clone(),
                result_brands: Default::default(),
                menu_links: Default::default(),
                spans: Default::default(),
                image_ratios: Default::default(),
                nodes: Vec::new(),
                head: Head::default(),
                truncated: false,
                truncations: Truncations::default(),
            },
            limits,
            text_bytes: 0,
            path: Vec::new(),
            gap: false,
            icon_rank: None,
            image_rank: 0,
            image_width: None,
            image_height: None,
            meta_description: false,
        })
    }

    pub fn mark_truncated(&mut self) {
        self.doc.truncated = true;
    }

    fn record_truncation(&mut self, reason: Truncation) {
        self.doc.record_body_truncation(reason);
    }

    fn record_text_truncation(&mut self, node_room: usize) {
        let total_room = self.limits.text_bytes as usize - self.text_bytes;
        if node_room <= total_room {
            self.record_truncation(Truncation::NodeTextBytes);
        }
        if total_room <= node_room {
            self.record_truncation(Truncation::TextBytes);
        }
    }

    pub fn push(&mut self, node: Node) -> Result<u32, DocError> {
        let index = self.doc.nodes.len();
        if index >= self.limits.nodes as usize {
            return Err(DocError::Nodes);
        }
        let level = match node.parent_index() {
            None => 0,
            Some(parent) => {
                self.path
                    .iter()
                    .rposition(|&at| at == parent)
                    .ok_or(DocError::Parent)?
                    + 1
            }
        };
        if level >= self.limits.depth as usize {
            return Err(DocError::Depth);
        }
        if matches!(node.role, Role::Heading{level:Some(n)} if !(1..=6).contains(&n))
            || node.destination.is_some() && node.role != Role::Link
            || node.image_source.is_some() && node.role != Role::Image
            || node
                .language
                .as_ref()
                .is_some_and(|l| node.role != Role::CodeBlock || !valid_language(l))
        {
            return Err(DocError::Role);
        }
        for url in [&node.destination, &node.image_source]
            .into_iter()
            .flatten()
        {
            check_url(url, self.limits.url_bytes as usize)?;
        }
        let size = node
            .name
            .len()
            .saturating_add(node.text.len())
            .saturating_add(node.language.as_deref().map_or(0, str::len))
            .saturating_add(node.link_language.as_deref().map_or(0, str::len))
            .saturating_add(node.element_id.as_deref().map_or(0, str::len));
        if size > self.limits.node_text_bytes as usize
            || size > self.limits.text_bytes as usize - self.text_bytes
        {
            return Err(DocError::Text);
        }
        self.text_bytes += size;
        self.path.truncate(level);
        self.path.push(index);
        self.doc.nodes.push(node);
        Ok(index as u32)
    }

    pub fn finish(mut self) -> Doc {
        for n in &mut self.doc.nodes {
            n.link_prefix_bytes = n.text.get(..n.link_prefix_bytes).map_or(0, |prefix| {
                prefix
                    .chars()
                    .filter(|&c| crate::visible_char(c))
                    .map(char::len_utf8)
                    .sum()
            });
            n.text.retain(crate::visible_char);
            n.name.retain(crate::visible_char);
            if let Some(id) = &mut n.element_id {
                let raw = id.len();
                id.retain(crate::visible_char);
                n.element_id_cleaned = id.len() != raw;
            }
        }
        self.doc.head.title.retain(crate::visible_char);
        self.doc.head.site_name.retain(crate::visible_char);
        self.doc.head.application_name.retain(crate::visible_char);
        for a in &mut self.doc.head.alternates {
            a.title.retain(crate::visible_char);
        }
        crate::linked::mark_answers(&mut self.doc.nodes, &self.doc.head);
        self.doc
    }
}

impl Marks {
    pub(crate) fn from_label(value: &str) -> Option<Self> {
        let v = value.trim().to_ascii_lowercase();
        Some(match v.rsplit('/').next()? {
            "acceptedanswer" | "accepted-answer" => Self::ACCEPTED,
            "suggestedanswer" | "suggested-answer" => Self::SUGGESTED,
            "sponsored" | "sponsoredcontent" => Self::SPONSORED,
            "ai overview"
            | "ai overviews"
            | "ai-overview"
            | "generated overview"
            | "ai-generated answer"
            | "ai-generated overview"
            | "ai answer"
            | "ai-answer"
            | "generative answer" => Self::GENERATED,
            "featured snippet" | "featured-snippet" | "b_ansfs" => Self::FEATURED,
            "calculator" | "converter" | "currency converter" | "unit converter" | "weather"
            | "weather card" | "translation" | "translator" | "map pack" | "local pack"
            | "clock" => Self::WIDGET,
            _ => return None,
        })
    }
}

pub const MAX_LANGUAGE_BYTES: usize = 32;
fn valid_language(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_LANGUAGE_BYTES
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+#_-".contains(&b))
}
pub use html::MAX_CHARSET_LABEL_BYTES;
