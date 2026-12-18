//! Draws views to pictures without a window.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{AnyWindowHandle, App, Entity, HeadlessAppContext, Pixels, Render, Size, Window};
use gpui_component::{Theme, ThemeMode};
use image::RgbaImage;

use crate::controls::AppIcon;
use crate::glyph::Assets;
use crate::tokens::{text, ActiveLook as _, Look};

/// The sites kept in the sidebar, in order.
const APPS: [&str; 10] = [
    "gmail",
    "google-calendar",
    "youtube",
    "github",
    "slack",
    "notion",
    "linear",
    "figma",
    "spotify",
    "whatsapp",
];

pub struct Studio {
    pub cx: HeadlessAppContext,
    dir: PathBuf,
    apps: Vec<AppIcon>,
}

impl Studio {
    pub fn new(dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let mut cx = HeadlessAppContext::with_platform(
            gpui_platform::current_text_system(),
            Arc::new(Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.text_system()
                .add_fonts(text::FILES.iter().map(|file| (*file).into()).collect())
        })?;
        let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/kept-sites");
        let apps = APPS
            .iter()
            .map(|name| {
                let path = kept.join(format!("{name}.rgba"));
                let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
                let side = ((bytes.len() / 4) as f32).sqrt() as u32;
                let image = RgbaImage::from_raw(side, side, bytes).context("a square icon")?;
                Ok(AppIcon::new(image))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self { cx, dir, apps })
    }

    pub fn apps(&self) -> Vec<AppIcon> {
        self.apps.clone()
    }

    /// Draws in `look` from here on.
    pub fn wear(&mut self, look: Look) {
        self.cx.update(|cx| install(look, cx));
    }

    /// Draws a view once it has come to rest.
    pub fn draw<V: Render + 'static>(
        &mut self,
        size: Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> anyhow::Result<RgbaImage> {
        let window: AnyWindowHandle = self.cx.open_window(size, build)?.into();
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.refresh(window)?;
        }
        let image = self.cx.capture_screenshot(window)?;
        self.cx
            .update_window(window, |_, window, _| window.remove_window())?;
        Ok(image)
    }

    pub fn refresh(&mut self, window: AnyWindowHandle) -> anyhow::Result<()> {
        self.cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })?;
        Ok(())
    }

    pub fn picture<V: Render + 'static>(
        &mut self,
        name: &str,
        size: Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> anyhow::Result<()> {
        let image = self.draw(size, build)?;
        self.save(name, &image)
    }

    pub fn save(&self, name: &str, image: &RgbaImage) -> anyhow::Result<()> {
        let path = self.dir.join(format!("{name}.png"));
        image.save(&path)?;
        println!("{} {}x{}", path.display(), image.width(), image.height());
        Ok(())
    }
}

/// Sets the look and dresses the kit's text editing in it.
fn install(look: Look, cx: &mut App) {
    cx.set_global(look);
    let mode = if look.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    let look = cx.look();
    Theme::update(cx, |theme| {
        theme.font_family = text::FAMILY.into();
        theme.font_size = text::BODY.size;
        let c = &mut theme.colors;
        c.background = gpui::transparent_black();
        c.foreground = look.ink.primary;
        c.muted_foreground = look.ink.tertiary;
        c.caret = look.accent.solid;
        c.selection = look.accent.wash;
    });
}
