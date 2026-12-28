//! Icons of the computer's apps and files. Each is read when its row is first
//! drawn, kept small, and gone with the launcher
//! but for the first ones.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{Context, RenderImage};
use zephium_find::What;
use zephium_ui::tokens::ActiveLook as _;

use super::Launcher;

/// How large an icon is read: twice the largest it is drawn.
const SIDE: u32 = 96;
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
    /// Sites whose kept icon was looked for.
    sites: HashSet<String>,
    /// Pages whose kept picture was looked for.
    pages: HashSet<String>,
    /// The marks that come with Zephium, and icons made to be seen on this
    /// ground.
    marks: crate::shell::icons::Icons,
}

/// Icons as they are held.
pub(super) type Kept = HashMap<Kind, Arc<RenderImage>>;

impl Icons {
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
            return Some(icon.clone());
        }
        if !self.icons.asked.insert(kind.clone()) {
            return None;
        }
        cx.spawn(async move |this, cx| {
            let of = kind.clone();
            let picture = cx
                .background_executor()
                .spawn(async move {
                    let picture = match &of {
                        Kind::App(_) => zephium_system::icon(&path, SIDE),
                        Kind::Folder => zephium_system::icon_of_kind("", true, SIDE),
                        Kind::File(ending) => zephium_system::icon_of_kind(ending, false, SIDE),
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
                    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // It may have closed since; then nobody wants it.
                if let Some(picture) = picture.filter(|_| this.icons.asked.contains(&kind)) {
                    if this.icons.kept.len() == MANY {
                        for (kind, old) in this.icons.kept.drain() {
                            this.icons.asked.remove(&kind);
                            cx.drop_image(old, None);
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
        if self.icons.pages.insert(url.clone()) {
            let there = self.around.find_picture(&url, cx);
            cx.spawn(async move |this, cx| {
                if there.await {
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
        }
        None
    }
}
