//! What is dragged out of a page and let go over the canvas. A page hands all
//! of it over, so every size is bounded and only web addresses are taken.

use gpui::{App, AsyncWindowContext, Pixels, Point, Window};
use std::{cell::RefCell, rc::Rc, sync::Arc};
use zephium_core::{geometry::Rect, ids::ItemId};

pub(crate) const MAX_TEXT: usize = 64 * 1024;
pub(crate) const MAX_URL: usize = 8 * 1024;
pub(crate) const MAX_PICTURE: usize = 32 * 1024 * 1024;
pub(crate) const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_TITLE: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    pub what: What,
    /// The page it was taken out of, where the system says so.
    pub from: Option<ItemId>,
    /// In the window, from its top left.
    pub at: Point<Pixels>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Link {
        url: String,
        title: Option<String>,
    },
    /// Its address, its bytes or both. The bytes begin as a PNG, JPEG, GIF,
    /// TIFF, BMP, WebP or AVIF does, and are not decoded here.
    Picture {
        url: Option<String>,
        bytes: Option<Arc<[u8]>>,
        /// Where the picture led, if it was a link.
        link: Option<String>,
    },
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    /// Something the canvas takes is over it, here.
    Over(Point<Pixels>),
    /// It went elsewhere, or was given up.
    Left,
    Dropped(Dragged),
}

type Callback = dyn FnMut(Drag, &mut Window, &mut App);

/// Who is told about the drags over one window.
pub(crate) struct Listener {
    window: AsyncWindowContext,
    on: RefCell<Box<Callback>>,
    canvas: RefCell<Option<Vec<Rect>>>,
}

impl Listener {
    pub fn new(
        window: &Window,
        cx: &App,
        on: impl FnMut(Drag, &mut Window, &mut App) + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            window: window.to_async(cx),
            on: RefCell::new(Box::new(on)),
            canvas: RefCell::default(),
        })
    }

    pub fn set_canvas(&self, rects: &[Rect]) {
        self.canvas.replace(Some(rects.to_vec()));
    }

    pub fn takes(&self, at: Point<Pixels>) -> bool {
        within(self.canvas.borrow().as_deref(), at)
    }

    /// Told on a later turn: the system calls in the middle of its own work.
    pub fn tell(self: &Rc<Self>, drag: Drag) {
        let this = Rc::downgrade(self);
        self.window
            .spawn(async move |cx| {
                let _ = cx.update(|window, cx| {
                    if let Some(this) = this.upgrade()
                        && let Ok(mut on) = this.on.try_borrow_mut()
                    {
                        on(drag, window, cx);
                    }
                });
            })
            .detach();
    }
}

/// All of the window is canvas until the caller says which parts are.
fn within(canvas: Option<&[Rect]>, at: Point<Pixels>) -> bool {
    let (x, y) = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
    canvas.is_none_or(|rects| {
        rects
            .iter()
            .any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
    })
}

/// The kinds one drag carries, as the page gave them.
#[derive(Default)]
pub(crate) struct Carried {
    pub url: Option<String>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub html: Option<String>,
    pub bytes: Option<Vec<u8>>,
    /// A picture is said to be there, whether or not its bytes could be taken.
    pub pictured: bool,
    /// Whether the hand took hold of a picture, where the page says so.
    pub on_picture: Option<bool>,
}

/// One drag is one thing, whatever number of kinds it carries.
pub(crate) fn choose(carried: Carried) -> Option<What> {
    let raw = carried.url.as_deref().map(str::trim);
    let raw = raw.filter(|url| !url.is_empty());
    let url = raw.and_then(web_url);
    let title = carried.title.as_deref().and_then(line);
    let title = title.filter(|title| Some(title.as_str()) != raw);
    let text = carried
        .text
        .filter(|text| !text.trim().is_empty() && text.len() <= MAX_TEXT);
    let address = text.as_deref().and_then(web_url);
    // Text that only repeats the address says nothing of its own, also where
    // the address is one that is refused.
    let prose = text.filter(|text| address.is_none() && raw != Some(text.trim()));
    let html = carried.html.filter(|html| html.len() <= MAX_HTML);
    let markup = html.as_deref().map(markup).unwrap_or_default();

    let bytes = carried
        .bytes
        .filter(|bytes| bytes.len() <= MAX_PICTURE && is_picture(bytes));
    // Marked words with a picture among them are words.
    let marked = markup.words && prose.is_some();
    // And a link is one, whatever picture comes along with it.
    let marked = marked || (carried.on_picture == Some(false) && url.is_some());
    let pictured = (carried.pictured || bytes.is_some()) && !marked;
    if pictured || (markup.image.is_some() && !markup.words && !marked) {
        let mut source = None;
        let mut bytes = bytes;
        if let Some(image) = markup.image.as_deref().map(str::trim) {
            match data_picture(image) {
                Some(decoded) => bytes = bytes.or(Some(decoded)),
                None => source = picture_url(image),
            }
        }
        // Without markup the one address is the picture's or where it leads.
        if source.is_none() && markup.image.is_none() {
            source = url.clone().filter(|url| names_picture(url));
        }
        if source.is_some() || bytes.is_some() {
            let link = markup
                .image_link
                .as_deref()
                .and_then(web_url)
                .or_else(|| url.clone())
                .filter(|link| Some(link) != source.as_ref());
            return Some(What::Picture {
                url: source,
                bytes: bytes.map(Arc::from),
                link,
            });
        }
    }

    if let Some(url) = url {
        let words = prose.as_deref().and_then(line);
        let own = prose.is_none()
            || words == title
            || (!markup.loose && markup.link.as_deref().and_then(web_url).as_ref() == Some(&url));
        // Otherwise the address is that of the page the words were marked in.
        if own {
            return Some(What::Link {
                url,
                title: title.or(words),
            });
        }
    }
    if let Some(text) = prose {
        return Some(What::Text(text));
    }
    let url = address.or_else(|| {
        let link = markup.link.as_deref().filter(|_| raw.is_none());
        link.and_then(web_url)
    })?;
    Some(What::Link { url, title })
}

fn web_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.len() > MAX_URL || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, rest) = url.split_once(':')?;
    let host = rest.strip_prefix("//")?;
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    (web && !host.is_empty() && !host.starts_with(['/', '?', '#'])).then(|| url.to_owned())
}

fn is_data_picture(url: &str) -> bool {
    url.get(..11)
        .is_some_and(|start| start.eq_ignore_ascii_case("data:image/"))
}

fn picture_url(url: &str) -> Option<String> {
    let data = is_data_picture(url) && url.len() <= MAX_URL && !url.chars().any(char::is_control);
    web_url(url).or_else(|| data.then(|| url.to_owned()))
}

/// The bytes a `data:image` address holds in base64.
fn data_picture(url: &str) -> Option<Vec<u8>> {
    if !is_data_picture(url) {
        return None;
    }
    let (kind, data) = url.split_once(',')?;
    if !kind.to_ascii_lowercase().ends_with(";base64") || data.len() / 4 > MAX_PICTURE / 3 + 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(data.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0u32);
    for c in data.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        held = (held << 6 | u32::from(value)) & 0x00ff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    (bytes.len() <= MAX_PICTURE && is_picture(&bytes)).then_some(bytes)
}

fn is_picture(bytes: &[u8]) -> bool {
    let starts: [&[u8]; 7] = [
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff",
        b"GIF87a",
        b"GIF89a",
        b"II*\0",
        b"MM\0*",
        b"BM",
    ];
    let at = |from: usize, mark: &[u8]| bytes.get(from..from + mark.len()) == Some(mark);
    starts.iter().any(|start| bytes.starts_with(start))
        || (at(0, b"RIFF") && at(8, b"WEBP"))
        || (at(4, b"ftyp") && (at(8, b"avif") || at(8, b"avis")))
}

fn names_picture(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let Some((_, ending)) = path.rsplit_once('.') else {
        return false;
    };
    [
        "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "svg", "tif", "tiff",
    ]
    .iter()
    .any(|known| ending.eq_ignore_ascii_case(known))
}

/// A title is one short line.
fn line(text: &str) -> Option<String> {
    let mut end = text.len().min(MAX_TITLE);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let line: String = text[..end]
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

#[derive(Default)]
struct Markup {
    image: Option<String>,
    /// The link the first picture lies in.
    image_link: Option<String>,
    link: Option<String>,
    words: bool,
    /// Words outside every link.
    loose: bool,
}

/// Looks through a fragment for the first picture, the first link and whether
/// there are words. It builds no tree and takes any input.
fn markup(html: &str) -> Markup {
    let mut found = Markup::default();
    let mut within: Option<String> = None;
    let mut linked = false;
    let mut rest = html;
    while !rest.is_empty() {
        let opens = rest.char_indices().find(|&(at, c)| {
            c == '<'
                && rest[at + 1..]
                    .starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
        });
        let (words, tag) = rest.split_at(opens.map_or(rest.len(), |(at, _)| at));
        if !words.replace("&nbsp;", " ").trim().is_empty() {
            found.words = true;
            found.loose |= !linked;
        }
        if let Some(comment) = tag.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(end) = tag_end(tag) else { break };
        let inner = &tag[1..end];
        rest = &tag[end + 1..];
        let closes = inner.starts_with('/');
        let inner = inner.trim_start_matches('/');
        let split = inner.find(|c: char| c.is_whitespace() || c == '/');
        let (name, attributes) = inner.split_at(split.unwrap_or(inner.len()));
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "a" if closes => (within, linked) = (None, false),
            "a" => {
                within = attribute(attributes, "href");
                linked = true;
                if found.link.is_none() {
                    found.link.clone_from(&within);
                }
            }
            "img" if found.image.is_none() => {
                found.image = attribute(attributes, "src");
                if found.image.is_some() {
                    found.image_link.clone_from(&within);
                }
            }
            "script" | "style" | "title" if !closes => {
                let close = format!("</{name}");
                let at = rest
                    .as_bytes()
                    .windows(close.len())
                    .position(|w| w.eq_ignore_ascii_case(close.as_bytes()));
                rest = at.map_or("", |at| &rest[at..]);
            }
            _ => {}
        }
    }
    found
}

/// Where a tag closes. A `>` in a quoted value does not close it.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    let mut value = false;
    for (at, c) in tag.bytes().enumerate() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == b'>' => return Some(at),
            None if value && (c == b'"' || c == b'\'') => (quote, value) = (Some(c), false),
            None => value = c == b'=' || (value && c.is_ascii_whitespace()),
        }
    }
    None
}

fn attribute(mut attributes: &str, wanted: &str) -> Option<String> {
    let space = |c: char| c.is_whitespace() || c == '/';
    loop {
        attributes = attributes.trim_start_matches(space);
        if attributes.is_empty() {
            return None;
        }
        let end = attributes
            .char_indices()
            .find(|&(at, c)| space(c) || (c == '=' && at > 0))
            .map_or(attributes.len(), |(at, _)| at);
        let (name, after) = attributes.split_at(end);
        let after = after.trim_start();
        let Some(after) = after.strip_prefix('=') else {
            attributes = after;
            continue;
        };
        let after = after.trim_start();
        let (value, next) = match after.chars().next() {
            Some(quote @ ('"' | '\'')) => after[1..].split_once(quote)?,
            _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
        };
        if name.eq_ignore_ascii_case(wanted) {
            return Some(plain(value));
        }
        attributes = next;
    }
}

/// The few entities an address is written with.
fn plain(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest entity taken is short, so a bare `&` costs little.
        let end = rest.bytes().take(12).position(|c| c == b';');
        let entity = end.and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                name => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        let (c, taken) = entity.unwrap_or(('&', 0));
        out.push(c);
        rest = &rest[taken + 1..];
    }
    out.push_str(rest);
    out
}

/// The marked part of what Windows calls "HTML Format", a header of byte
/// offsets before the markup.
#[cfg(any(windows, test))]
pub(crate) fn fragment(data: &[u8]) -> Option<String> {
    let find = |mark: &[u8]| data.windows(mark.len()).position(|w| w == mark);
    let offset = |name: &[u8]| {
        let after = &data[find(name)? + name.len()..];
        let digits = after.iter().take_while(|c| c.is_ascii_digit()).count();
        std::str::from_utf8(&after[..digits])
            .ok()?
            .parse::<usize>()
            .ok()
    };
    let given = offset(b"StartFragment:")
        .zip(offset(b"EndFragment:"))
        .and_then(|(start, end)| data.get(start..end));
    let marked = || {
        let start = find(b"<!--StartFragment-->")?;
        let end = find(b"<!--EndFragment-->")?;
        data.get(start..end)
    };
    let part = given.or_else(marked)?;
    Some(String::from_utf8_lossy(part).into_owned())
}

/// Text Windows gives as UTF-16, up to its first zero.
#[cfg(any(windows, test))]
pub(crate) fn wide(data: &[u8]) -> String {
    let units = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// An address on one line and its title on the next.
#[cfg(any(windows, test))]
pub(crate) fn url_and_title(list: &str) -> (Option<String>, Option<String>) {
    let mut lines = list.lines().map(str::trim);
    let url = lines.find(|line| !line.is_empty()).map(str::to_owned);
    let title = lines.next().filter(|line| !line.is_empty());
    (url, title.map(str::to_owned))
}

/// A device independent bitmap as a BMP file, which is the same bytes after
/// fourteen that say where the pixels begin.
#[cfg(any(windows, test))]
pub(crate) fn bitmap(dib: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let (compression, used) = (word(16)?, word(32)?);
    let plain = matches!(header, 40 | 108 | 124)
        && matches!(bits, 1 | 4 | 8 | 16 | 24 | 32)
        && matches!(compression, 0 | 3)
        && used <= 256
        && dib.len() <= MAX_PICTURE - 14;
    if !plain {
        return None;
    }
    let colors = match used {
        0 if bits <= 8 => 1 << bits,
        used => used,
    };
    let masks = if header == 40 && compression == 3 {
        12
    } else {
        0
    };
    let pixels = header + masks + colors * 4;
    if pixels as usize >= dib.len() {
        return None;
    }
    let mut file = Vec::with_capacity(dib.len() + 14);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&u32::try_from(dib.len() + 14).ok()?.to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(pixels + 14).to_le_bytes());
    file.extend_from_slice(dib);
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn text(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn link(url: &str, title: Option<&str>) -> Option<What> {
        Some(What::Link {
            url: url.into(),
            title: title.map(Into::into),
        })
    }

    fn picture(url: Option<&str>, bytes: Option<&[u8]>, link: Option<&str>) -> Option<What> {
        Some(What::Picture {
            url: url.map(Into::into),
            bytes: bytes.map(Arc::from),
            link: link.map(Into::into),
        })
    }

    #[test]
    fn a_link_keeps_its_title_and_its_address_as_text_adds_nothing() {
        let carried = Carried {
            url: text("https://a.example/x"),
            title: text(" A \n page "),
            text: text("https://a.example/x"),
            ..Default::default()
        };
        assert_eq!(
            choose(carried),
            link("https://a.example/x", Some("A   page"))
        );
        let anchor = Carried {
            url: text("https://a.example/x"),
            text: text("Read on"),
            html: text(r#"<meta charset="utf-8"><a href="https://a.example/x">Read on</a>"#),
            ..Default::default()
        };
        assert_eq!(choose(anchor), link("https://a.example/x", Some("Read on")));
        let only_text = Carried {
            text: text(" https://a.example/y\n"),
            ..Default::default()
        };
        assert_eq!(choose(only_text), link("https://a.example/y", None));
    }

    #[test]
    fn a_link_stays_one_whatever_picture_comes_along_with_it() {
        let carried = |on_picture| Carried {
            url: text("https://a.example/walk"),
            title: text("The walk"),
            text: text("https://a.example/walk"),
            bytes: Some(PNG.to_vec()),
            pictured: true,
            on_picture,
            ..Default::default()
        };
        let walk = link("https://a.example/walk", Some("The walk"));
        assert_eq!(choose(carried(Some(false))), walk);
        let lead = picture(None, Some(PNG), Some("https://a.example/walk"));
        // So it is where the page can't tell.
        assert_eq!(choose(carried(Some(true))), lead);
        assert_eq!(choose(carried(None)), lead);
        // Nothing else is there to take.
        let alone = Carried {
            url: None,
            text: None,
            title: None,
            ..carried(Some(false))
        };
        assert_eq!(choose(alone), picture(None, Some(PNG), None));
    }

    #[test]
    fn marked_text_wins_over_the_address_of_its_page() {
        let carried = Carried {
            url: text("https://a.example/page"),
            title: text("The page"),
            text: text("two marked words"),
            html: text(r#"<p>two <a href="https://b.example/">marked</a> words</p>"#),
            ..Default::default()
        };
        assert_eq!(choose(carried), Some(What::Text("two marked words".into())));
        let with_picture = Carried {
            text: text("a caption"),
            html: text(r#"<p>a caption<img src="https://a.example/i.png"></p>"#),
            bytes: Some(PNG.to_vec()),
            ..Default::default()
        };
        assert_eq!(choose(with_picture), Some(What::Text("a caption".into())));
    }

    #[test]
    fn a_picture_inside_a_link_is_a_picture_that_keeps_it() {
        let by_address = Carried {
            url: text("https://a.example/story"),
            text: text("https://a.example/story"),
            html: text(r#"<img alt="x > y" src="https://a.example/i.jpg?a=1&amp;b=2">"#),
            ..Default::default()
        };
        assert_eq!(
            choose(by_address),
            picture(
                Some("https://a.example/i.jpg?a=1&b=2"),
                None,
                Some("https://a.example/story")
            )
        );
        let by_markup = Carried {
            html: text(
                "<a href='https://a.example/story'><img src=https://a.example/i.png></a><a href=https://b.example/>",
            ),
            bytes: Some(PNG.to_vec()),
            pictured: true,
            ..Default::default()
        };
        assert_eq!(
            choose(by_markup),
            picture(
                Some("https://a.example/i.png"),
                Some(PNG),
                Some("https://a.example/story")
            )
        );
        let alone = Carried {
            url: text("https://a.example/i.PNG"),
            bytes: Some(PNG.to_vec()),
            pictured: true,
            ..Default::default()
        };
        assert_eq!(
            choose(alone),
            picture(Some("https://a.example/i.PNG"), Some(PNG), None)
        );
        let too_big_to_take = Carried {
            url: text("https://a.example/i.webp"),
            pictured: true,
            ..Default::default()
        };
        assert_eq!(
            choose(too_big_to_take),
            picture(Some("https://a.example/i.webp"), None, None)
        );
    }

    #[test]
    fn only_web_and_picture_addresses_are_taken() {
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<p>",
            "https://",
            "https:///x",
            "http:a.example",
            "https://a.example/\u{0}",
            "https://a.example/ b",
        ] {
            let carried = Carried {
                url: text(bad),
                text: text(bad),
                html: Some(format!(r#"<a href="{bad}"></a><img src="{bad}">"#)),
                ..Default::default()
            };
            assert_eq!(choose(carried), None, "{bad}");
        }
        assert_eq!(
            web_url(&format!("https://a.example/{}", "a".repeat(MAX_URL))),
            None
        );
        let oversized = Carried {
            text: Some("a".repeat(MAX_TEXT + 1)),
            bytes: Some(b"not a picture".to_vec()),
            ..Default::default()
        };
        assert_eq!(choose(oversized), None);
    }

    #[test]
    fn a_data_picture_comes_as_its_bytes() {
        let carried = Carried {
            html: text(r#"<img src="data:image/png;base64,iVBORw0KGgpy ZXN0">"#),
            ..Default::default()
        };
        assert_eq!(choose(carried), picture(None, Some(PNG), None));
        for bad in [
            "data:image/png;base64,!!!!",
            "data:image/png;base64,AAAA",
            "data:image/png,raw",
            "data:image/png;base64",
            "data:imagé",
        ] {
            assert_eq!(data_picture(bad), None);
        }
        let drawing = Carried {
            html: text(r#"<img src="data:image/svg+xml,%3Csvg/%3E">"#),
            ..Default::default()
        };
        assert_eq!(
            choose(drawing),
            picture(Some("data:image/svg+xml,%3Csvg/%3E"), None, None)
        );
    }

    #[test]
    fn markup_is_read_however_it_is_broken() {
        let found = markup(
            "<!-- <img src=no> --><style>a{content:'<img src=no>'}</STYLE>\
             <p>&nbsp; </p><IMG SRC = \"https://a.example/&#x41;&#66;&bad;&\">",
        );
        assert_eq!(found.image.as_deref(), Some("https://a.example/AB&bad;&"));
        assert!(!found.words && found.link.is_none());
        assert!(markup("1 < 2").words);
        for broken in [
            "<",
            "<a",
            "<a href=\"",
            "<img src='é",
            "<!--",
            "<script>",
            "</",
            "<a =x = >é&#",
            "&é;<p ===\"\">",
            "<img src=&#1114112;>",
        ] {
            markup(broken);
        }
    }

    #[test]
    fn the_windows_shapes_are_read() {
        // The offsets count bytes from the start of the header.
        let header = "Version:0.9\r\nStartFragment:0000000063\r\nEndFragment:0000000071\r\n";
        let html = format!("{header}<b>x</b>");
        assert_eq!(header.len(), 63);
        assert_eq!(fragment(html.as_bytes()).as_deref(), Some("<b>x</b>"));
        let marked = b"StartFragment:999\r\n<!--StartFragment--><i>y</i><!--EndFragment-->";
        assert_eq!(
            fragment(marked).as_deref(),
            Some("<!--StartFragment--><i>y</i>")
        );
        assert_eq!(fragment(b"StartFragment:9\r\nEndFragment:2\r\n"), None);
        assert_eq!(fragment(b""), None);

        let units =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        assert_eq!(wide(&units("aé\0b")), "aé");
        assert_eq!(wide(&[0x41]), "");
        assert_eq!(wide(&[0x00, 0xd8]), "\u{fffd}");
        assert_eq!(
            url_and_title("https://a.example/\r\nTitle\r\n"),
            (text("https://a.example/"), text("Title"))
        );
        assert_eq!(url_and_title("\n"), (None, None));

        let mut dib = vec![0; 44];
        dib[0] = 40;
        dib[14] = 32;
        let file = bitmap(&dib).unwrap();
        assert!(is_picture(&file));
        assert_eq!((file.len(), file[2], file[10]), (58, 58, 54));
        dib[14] = 8;
        assert_eq!(bitmap(&dib), None);
        dib[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(bitmap(&dib), None);
        assert_eq!(bitmap(&[40, 0]), None);
    }

    #[test]
    fn only_the_parts_said_to_be_canvas_take_a_drag() {
        let at = point(px(10.), px(10.));
        assert!(within(None, at));
        assert!(!within(Some(&[]), at));
        assert!(within(Some(&[Rect::new(0., 0., 11., 11.)]), at));
        assert!(!within(Some(&[Rect::new(0., 0., 10., 11.)]), at));
    }
}
