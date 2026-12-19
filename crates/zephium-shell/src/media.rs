//! Pictures and icons, decoded once and kept while their card lives.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::Arc;

use gpui::{App, RenderImage};
use image::{Frame, ImageReader, Limits, RgbaImage};

use crate::model::CardId;

#[derive(Default)]
pub struct Media {
    pictures: indexmap::IndexMap<CardId, Arc<RenderImage>>,
    picture_bytes: usize,
    icons: HashMap<CardId, Arc<RenderImage>>,
    /// The last icon seen for each site, so a new page there has one at once.
    sites: HashMap<String, Arc<RenderImage>>,
    recent: VecDeque<String>,
}

impl Media {
    pub fn picture(&self, id: CardId) -> Option<Arc<RenderImage>> {
        self.pictures.get(&id).cloned()
    }

    pub fn icon(&self, id: CardId, site: Option<&str>) -> Option<Arc<RenderImage>> {
        self.icons
            .get(&id)
            .or_else(|| site.and_then(|s| self.sites.get(s)))
            .cloned()
    }

    pub fn set_picture(&mut self, id: CardId, picture: Arc<RenderImage>, cx: &mut App) {
        const PICTURE_BYTES: usize = 96 * 1024 * 1024;
        let size = picture.as_bytes(0).map_or(0, <[u8]>::len);
        if size > PICTURE_BYTES {
            return;
        }
        self.forget_picture(id, cx);
        while self.picture_bytes + size > PICTURE_BYTES {
            let Some((&old, _)) = self.pictures.first() else {
                break;
            };
            self.forget_picture(old, cx);
        }
        self.picture_bytes += size;
        self.pictures.insert(id, picture);
    }
    fn forget_picture(&mut self, id: CardId, cx: &mut App) {
        if let Some(old) = self.pictures.shift_remove(&id) {
            self.picture_bytes -= old.as_bytes(0).map_or(0, <[u8]>::len);
            cx.drop_image(old, None);
        }
    }

    pub fn set_icon(
        &mut self,
        id: CardId,
        site: Option<String>,
        icon: Arc<RenderImage>,
        cx: &mut App,
    ) {
        if let Some(site) = site {
            self.set_site_icon(site, icon.clone(), cx);
        }
        if let Some(old) = self.icons.insert(id, icon) {
            cx.drop_image(old, None);
        }
    }

    /// A site's icon, from any page seen there.
    pub fn site_icon(&self, site: &str) -> Option<Arc<RenderImage>> {
        self.sites.get(site).cloned()
    }

    pub fn set_site_icon(&mut self, site: String, icon: Arc<RenderImage>, cx: &mut App) {
        self.recent.retain(|s| s != &site);
        self.recent.push_back(site.clone());
        if let Some(old) = self.sites.insert(site, icon) {
            cx.drop_image(old, None);
        }
        if self.recent.len() > 256
            && let Some(site) = self.recent.pop_front()
            && let Some(old) = self.sites.remove(&site)
        {
            cx.drop_image(old, None);
        }
    }

    pub fn forget(&mut self, id: CardId, cx: &mut App) {
        self.forget_picture(id, cx);
        if let Some(old) = self.icons.remove(&id) {
            cx.drop_image(old, None);
        }
    }
}

/// The marks Zephium carries for well-known sites, so an app has its own
/// icon from the first start, before its page has ever been opened.
pub fn bundled_mark(site: &str) -> Option<RenderImage> {
    macro_rules! mark {
        ($file:literal) => {
            include_bytes!(concat!("../../../assets/kept-sites/", $file))
        };
    }
    let bytes: &[u8] = match site {
        "youtube.com" | "m.youtube.com" => mark!("youtube.png"),
        "github.com" => mark!("github.png"),
        "mail.google.com" => mark!("gmail.png"),
        "calendar.google.com" => mark!("google-calendar.png"),
        "wikipedia.org" | "en.wikipedia.org" => {
            let pixels = mark!("wikipedia.rgba").to_vec();
            return Some(render(RgbaImage::from_raw(32, 32, pixels)?));
        }
        "app.slack.com" | "slack.com" => mark!("slack.png"),
        "notion.so" => mark!("notion.png"),
        "linear.app" => mark!("linear.png"),
        "figma.com" => mark!("figma.png"),
        "chatgpt.com" => mark!("chatgpt.png"),
        "claude.ai" => mark!("claude.png"),
        "open.spotify.com" => mark!("spotify.png"),
        "web.whatsapp.com" => mark!("whatsapp.png"),
        _ => return None,
    };
    decode(bytes, 96)
}

/// The site part of an address, for icons and quiet labels.
pub fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// What a person calls the site at `url`: a known name, else its address
/// without the scheme, port or path. Never the raw address.
pub fn site_name(url: &str) -> Option<String> {
    site(url).map(|s| zephium_host::product::site_name(&s))
}

/// Decodes a picture, at most `side` pixels on its longer edge.
pub fn decode(bytes: &[u8], side: u32) -> Option<RenderImage> {
    if bytes.len() > 48 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let rgba = if decoded.width().max(decoded.height()) > side {
        decoded.thumbnail(side, side).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    Some(render(rgba))
}

/// Wraps straight RGBA pixels for painting.
pub fn render(mut rgba: RgbaImage) -> RenderImage {
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    RenderImage::new(vec![Frame::new(rgba)])
}

/// Width over height of a picture.
pub fn aspect(image: &RenderImage) -> f32 {
    let s = image.size(0);
    if s.height.0 > 0 {
        s.width.0 as f32 / s.height.0 as f32
    } else {
        1.
    }
}
