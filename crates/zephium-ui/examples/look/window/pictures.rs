//! Every picture the window shows, drawn once at the size it is shown.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{px, App, DevicePixels, Pixels, RenderImage, Size, SvgSize};

use super::pages::{self, Page};
use zephium_ui::parts::AppIcon;
use zephium_ui::tokens::{size, space, Mode};

/// Pictures are drawn at twice the size in points.
const SCALE: f32 = 2.;

pub const CARD: Pixels = px(226.);
/// A page in a group of them.
pub const SMALL: Pixels = px(196.);
/// A page with the canvas to itself.
pub const LARGE: Pixels = px(440.);
pub const THUMB: Pixels = px(150.);
pub const FILE: Pixels = px(64.);
pub const PRODUCT: Pixels = px(30.);

#[derive(Clone)]
pub struct Pictures {
    pages: Arc<HashMap<(Page, i32), Arc<RenderImage>>>,
    icons: HashMap<Page, Arc<RenderImage>>,
    products: HashMap<Page, Arc<RenderImage>>,
    /// What stands behind the window, dark and light. A real window has the
    /// real desktop there.
    desktops: Option<[Arc<RenderImage>; 2]>,
    pub apps: Vec<AppIcon>,
}

fn key(width: Pixels) -> i32 {
    f32::from(width).round() as i32
}

/// How tall a page's picture is at `width`.
pub fn page_height(width: Pixels) -> Pixels {
    (width * (pages::HEIGHT / pages::WIDTH)).round()
}

fn draw(drawing: &str, w: Pixels, h: Pixels, cx: &App) -> anyhow::Result<Arc<RenderImage>> {
    let side = |v: Pixels| DevicePixels((f32::from(v) * SCALE).round() as i32);
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(drawing.as_bytes())?;
    Ok(renderer.render_parsed(
        &parsed,
        SvgSize::ExactSize(Size {
            width: side(w),
            height: side(h),
        }),
    )?)
}

/// Breaks up the steps a wide soft gradient shows at eight bits.
fn smooth(picture: Arc<RenderImage>) -> Arc<RenderImage> {
    let side = picture.size(0);
    let mut bytes = picture.as_bytes(0).unwrap_or_default().to_vec();
    let mut seed = 0x9e37_79b9_u32;
    for pixel in bytes.as_chunks_mut::<4>().0 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed % 7) as i16 - 3;
        for channel in &mut pixel[..3] {
            *channel = (*channel as i16 + noise).clamp(0, 255) as u8;
        }
    }
    let image = image::RgbaImage::from_raw(side.width.0 as u32, side.height.0 as u32, bytes)
        .unwrap_or_default();
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

impl Pictures {
    pub fn new(apps: Vec<AppIcon>, cx: &App) -> anyhow::Result<Self> {
        let mut sizes = HashMap::new();
        let frame = space::s4() * 2.;
        let shown = [
            (Page::Guide, vec![LARGE - frame]),
            (Page::Ticket, vec![FILE]),
            (Page::Sony, vec![CARD - frame]),
            (Page::Bose, vec![CARD - frame]),
            (Page::Sennheiser, vec![CARD - frame]),
            (Page::Review, vec![SMALL - frame, THUMB]),
            (Page::Thread, vec![SMALL - frame, (THUMB * 0.9).round()]),
            (Page::Video, vec![SMALL - frame, (THUMB * 0.8).round()]),
        ];
        for (page, widths) in shown {
            let drawing = page.drawing();
            for width in widths {
                let picture = draw(&drawing, width, page_height(width), cx)
                    .with_context(|| page.title().to_string())?;
                sizes.insert((page, key(width)), picture);
            }
        }
        let mut pictures = Self {
            pages: Arc::new(sizes),
            icons: HashMap::new(),
            products: HashMap::new(),
            desktops: None,
            apps,
        };
        for page in Page::ALL {
            pictures
                .icons
                .insert(page, draw(&page.icon(), size::mark(), size::mark(), cx)?);
            if let Some(product) = page.product() {
                pictures
                    .products
                    .insert(page, draw(&product, PRODUCT, PRODUCT, cx)?);
            }
        }
        Ok(pictures)
    }

    /// A page drawn for `width`.
    pub fn page(&self, page: Page, width: Pixels) -> Arc<RenderImage> {
        self.pages[&(page, key(width))].clone()
    }
    /// The same with the size it was drawn for.
    pub fn sized(&self, page: Page, width: Pixels) -> (Arc<RenderImage>, Size<Pixels>) {
        let size = Size::new(width, page_height(width));
        (self.page(page, width), size)
    }
    pub fn icon(&self, page: Page) -> Arc<RenderImage> {
        self.icons[&page].clone()
    }
    pub fn product(&self, page: Page) -> Option<Arc<RenderImage>> {
        self.products.get(&page).cloned()
    }
    /// Puts a desktop of `size` behind the window.
    pub fn with_desktop(mut self, size: Size<Pixels>, cx: &App) -> anyhow::Result<Self> {
        let drawn = |dark: bool| {
            let drawing = pages::desktop(size.width.into(), size.height.into(), dark);
            draw(&drawing, size.width, size.height, cx).map(smooth)
        };
        self.desktops = Some([drawn(true)?, drawn(false)?]);
        Ok(self)
    }
    pub fn desktop(&self, mode: Mode) -> Option<Arc<RenderImage>> {
        let [dark, light] = self.desktops.as_ref()?;
        Some(if mode == Mode::Dark { dark } else { light }.clone())
    }
}
