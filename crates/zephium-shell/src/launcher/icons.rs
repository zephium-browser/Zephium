//! Icons of the computer's apps and files. Each is read when its row is first
//! drawn, kept small, and gone with the launcher
//! but for the first ones.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{AppContext as _, Context, Hsla, RenderImage};
use zephium_find::What;
use zephium_ui::tokens::ActiveLook as _;

use super::Launcher;

/// How large an icon is read: twice the largest it is drawn.
const SIDE: u32 = 128;
/// The same for the one that stands large, and how many of those are held.
const LARGE: u32 = 256;
const LARGES: usize = 3;
/// Icons held at once; past this many all are read anew as they are seen.
const MANY: usize = 96;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    App(String),
    Folder,
    /// Every file that ends like this.
    File(String),
}

#[derive(Default)]
pub(super) struct Icons {
    kept: Kept,
    asked: HashSet<Kind>,
    /// Those that stood large last.
    large: Vec<(Kind, Icon)>,
    asked_large: HashSet<Kind>,
    /// Pages whose picture was read only after its words were there.
    came: HashSet<String>,
    tints: HashMap<String, Option<Hsla>>,
    /// Sites whose kept icon was looked for.
    sites: HashSet<String>,
    /// Pages whose kept picture was looked for.
    pages: HashSet<String>,
    /// The marks that come with Zephium, and icons made to be seen on this
    /// ground.
    marks: crate::shell::icons::Icons,
}

/// One of them, and its colour if it has any.
#[derive(Clone)]
pub(super) struct Icon {
    picture: Arc<RenderImage>,
    tint: Option<Hsla>,
}

/// Icons as they are held.
pub(super) type Kept = HashMap<Kind, Icon>;

/// The colour that says most in it. Nothing for one that is grey.
fn tint_of(picture: &RenderImage) -> Option<Hsla> {
    const SHADES: usize = 12;
    let pixels = picture.as_bytes(0)?.as_chunks::<4>().0;
    let mut shades = [([0_f32; 3], 0_f32); SHADES];
    let mut all = 0_f32;
    for [blue, green, red, over] in pixels.iter().step_by(3) {
        if *over < 160 {
            continue;
        }
        all += 1.;
        let parts = [red, green, blue].map(|part| f32::from(*part) / 255.);
        let colour = Hsla::from(gpui::Rgba {
            r: parts[0],
            g: parts[1],
            b: parts[2],
            a: 1.,
        });
        let most = parts.into_iter().fold(0., f32::max);
        let least = parts.into_iter().fold(1., f32::min);
        let weight = (most - least) * most;
        let (sum, there) = &mut shades[(colour.h * SHADES as f32) as usize % SHADES];
        for (sum, part) in sum.iter_mut().zip(parts) {
            *sum += part * weight;
        }
        *there += weight;
    }
    let (sum, there) = shades.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    // A little colour on much grey is not its colour.
    (there > all * 0.04).then(|| {
        let [r, g, b] = sum.map(|part| part / there);
        gpui::Rgba { r, g, b, a: 1. }.into()
    })
}

/// Reads one, away from the interface.
fn read(kind: &Kind, path: &str, side: u32) -> Option<Icon> {
    let picture = match kind {
        Kind::App(_) => zephium_system::icon(path, side),
        Kind::Folder => zephium_system::icon_of_kind("", true, side),
        Kind::File(ending) => zephium_system::icon_of_kind(ending, false, side),
    }?;
    let (side, mut bgra) = (picture.side, picture.bgra);
    // What is drawn is multiplied by its cover then.
    for at in bgra.as_chunks_mut::<4>().0 {
        let over = u32::from(at[3]);
        for colour in &mut at[..3] {
            let whole = (u32::from(*colour) * 255).checked_div(over);
            *colour = whole.unwrap_or_default().min(255) as u8;
        }
    }
    let picture = image::RgbaImage::from_raw(side, side, bgra)?;
    let picture = Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
    Some(Icon {
        tint: tint_of(&picture),
        picture,
    })
}

impl Icons {
    /// Its name while it comes in, if it was read late.
    pub fn came(&self, url: &str) -> Option<gpui::SharedString> {
        self.came
            .contains(url)
            .then(|| format!("came {url}").into())
    }

    /// Something else is looked at now.
    pub fn seen_anew(&mut self) {
        self.came.clear();
    }

    pub fn new(kept: Kept) -> Self {
        Self {
            asked: kept.keys().cloned().collect(),
            kept,
            ..Self::default()
        }
    }
}

impl Launcher {
    pub(super) fn icons_of(&self, things: &[What]) -> Kept {
        let icon = |what| {
            let (kind, _) = self.kind(what)?;
            let icon = self.icons.kept.get(&kind)?.clone();
            Some((kind, icon))
        };
        things.iter().filter_map(icon).collect()
    }

    fn kind(&self, what: &What) -> Option<(Kind, String)> {
        match what {
            What::App(id) => {
                let installed = self.computer.installed.borrow();
                let app = installed.iter().find(|app| app.id == *id)?;
                Some((Kind::App(id.clone()), app.path.clone()))
            }
            What::File(path) => {
                let name = path.rsplit(['/', '\\']).next()?;
                let kind = match name.rsplit_once('.') {
                    Some((_, ending)) if ending.len() <= 12 => Kind::File(ending.to_lowercase()),
                    _ if self.folders.contains(path) => Kind::Folder,
                    _ => Kind::File(String::new()),
                };
                Some((kind, path.clone()))
            }
            _ => None,
        }
    }

    /// The icon of an app or a file, or nothing until it has been read.
    pub(super) fn icon(&mut self, what: &What, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let (kind, path) = self.kind(what)?;
        if let Some(icon) = self.icons.kept.get(&kind) {
            return Some(icon.picture.clone());
        }
        if !self.icons.asked.insert(kind.clone()) {
            return None;
        }
        cx.spawn(async move |this, cx| {
            let of = kind.clone();
            let picture = cx
                .background_spawn(async move { read(&of, &path, SIDE) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // It may have closed since; then nobody wants it.
                if let Some(picture) = picture.filter(|_| this.icons.asked.contains(&kind)) {
                    if this.icons.kept.len() == MANY {
                        for (kind, old) in this.icons.kept.drain() {
                            this.icons.asked.remove(&kind);
                            cx.drop_image(old.picture, None);
                        }
                    }
                    this.icons.kept.insert(kind, picture);
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }

    /// The same as it stands large, with its colour. The small one stands there
    /// until it was read.
    pub(super) fn large_icon(
        &mut self,
        what: &What,
        cx: &mut Context<Self>,
    ) -> (Option<Arc<RenderImage>>, Option<Hsla>) {
        let Some((kind, path)) = self.kind(what) else {
            return (None, None);
        };
        let large = self.icons.large.iter().find(|(there, _)| *there == kind);
        if let Some((_, icon)) = large {
            return (Some(icon.picture.clone()), icon.tint);
        }
        if self.icons.asked_large.insert(kind.clone()) {
            let of = kind.clone();
            let read = cx.background_spawn(async move { read(&of, &path, LARGE) });
            let kind = kind.clone();
            cx.spawn(async move |this, cx| {
                let icon = read.await;
                let _ = this.update(cx, |this, cx| {
                    let Some(icon) = icon else { return };
                    if this.icons.large.len() == LARGES {
                        let (kind, old) = this.icons.large.remove(0);
                        this.icons.asked_large.remove(&kind);
                        cx.drop_image(old.picture, None);
                    }
                    this.icons.large.push((kind, icon));
                    cx.notify();
                });
            })
            .detach();
        }
        let small = self.icons.kept.get(&kind);
        (
            small.map(|icon| icon.picture.clone()),
            small.and_then(|icon| icon.tint),
        )
    }

    /// The colour of a site, as its icon has it.
    pub(super) fn site_tint(&mut self, url: &str, cx: &mut Context<Self>) -> Option<Hsla> {
        let site = crate::media::site(url)?;
        if let Some(tint) = self.icons.tints.get(&site) {
            return *tint;
        }
        let tint = tint_of(&*self.site_mark(url, cx)?);
        self.icons.tints.insert(site, tint);
        tint
    }

    /// The icon of a page's site.
    pub(super) fn site_mark(
        &mut self,
        url: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let site = crate::media::site(url)?;
        let own = self.around.site_icon(&site, cx);
        if let Some(icon) = own.or_else(|| self.icons.marks.bundled(&site)) {
            return Some(self.icons.marks.tune(icon, cx.look().is_dark()));
        }
        if self.icons.sites.insert(site) {
            let there = self.around.find_site_icon(url, cx);
            cx.spawn(async move |this, cx| {
                if there.await {
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        }
        None
    }

    /// A page as it was seen last.
    pub(super) fn seen(
        &mut self,
        page: &zephium_find::Found,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if let Some(picture) = self.around.picture(page, cx) {
            return Some(picture);
        }
        let url = page.url.clone()?;
        // Nobody looks yet at what a word that is still typed leads to. What
        // is open is only a few.
        let open = matches!(page.what, What::Card(..));
        if !open && self.rests.is_some() && self.with.is_none() {
            return None;
        }
        if self.icons.pages.insert(url.clone()) {
            let there = self.around.find_picture(&url, cx);
            cx.spawn(async move |this, cx| {
                if there.await {
                    let _ = this.update(cx, |this, cx| {
                        this.icons.came.insert(url);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        None
    }
}
