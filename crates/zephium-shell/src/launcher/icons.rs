//! Icons of the computer's apps and files. Each is read when its row is first
//! drawn, kept small, and gone with the launcher
//! but for the first ones.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Hsla, RenderImage};
use zephium_find::{Found, What};
use zephium_host::folders::Folder;
use zephium_ui::parts::launcher::Face;
use zephium_ui::tokens::ActiveLook as _;

use super::{folders, Launcher};

/// How large an icon is read: twice the largest it is drawn.
const SIDE: u32 = 128;
/// How large a document is seen: twice the room there is beside the rows. And
/// how many of those are held.
const DOCUMENT: u32 = 600;
const DOCUMENTS: usize = 6;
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
    /// The first pages of documents, once the system was asked for them.
    documents: Vec<(String, Document)>,
    /// Pages whose picture was read only after its words were there.
    came: HashSet<String>,
    tints: HashMap<String, Option<Hsla>>,
    /// Sites whose kept icon was looked for.
    sites: HashSet<String>,
    /// Pages whose kept picture was looked for, and whether that is over.
    pages: HashMap<String, bool>,
    /// The marks that come with Zephium, and icons made to be seen on this
    /// ground.
    marks: crate::shell::icons::Icons,
}

/// Nothing until the system answered, and then what it drew, if it did.
type Document = Option<Option<Arc<RenderImage>>>;

/// Icons as they are held.
pub(super) type Kept = HashMap<Kind, Arc<RenderImage>>;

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
fn read(kind: &Kind, path: &str) -> Option<Arc<RenderImage>> {
    let picture = match kind {
        Kind::App(_) => zephium_system::icon(path, SIDE),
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
}

/// Whether a file can be looked at without a question of the system. A Mac asks
/// the person before an app may look into some folders, and nobody who only
/// types a name wants to be asked: those are left alone until they allowed it.
fn may_be_seen(path: &str, home: Option<&Path>, allowed: &[Folder]) -> bool {
    if cfg!(not(target_os = "macos")) {
        // A file of another computer may be a long way off.
        return !path.starts_with(r"\\");
    }
    let within = home.and_then(|home| Path::new(path).strip_prefix(home).ok());
    let first = within.and_then(|within| within.components().next());
    let first = first.map(|first| first.as_os_str().to_string_lossy().into_owned());
    first.is_some_and(|first| {
        let asks = Folder::ALL.into_iter().find(|asks| asks.name() == first);
        asks.map_or(!matches!(first.as_str(), "Library" | ".Trash"), |asks| {
            allowed.contains(&asks)
        })
    })
}

impl Icons {
    /// Its name while it comes in, if it was read late.
    pub fn came(&self, url: &str) -> Option<gpui::SharedString> {
        self.came
            .contains(url)
            .then(|| format!("came {url}").into())
    }

    /// What is there is seen anew, with the pictures it has by now.
    pub fn seen_anew(&mut self) {
        self.came.clear();
    }

    /// Its picture may still come.
    pub fn is_looked_for(&self, url: &str) -> bool {
        self.pages.get(url) == Some(&false)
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
            return Some(icon.clone());
        }
        if !self.icons.asked.insert(kind.clone()) {
            return None;
        }
        cx.spawn(async move |this, cx| {
            let of = kind.clone();
            let picture = cx.background_spawn(async move { read(&of, &path) }).await;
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

    /// The first page of a document, or a picture as it is. Nothing while the
    /// system still draws it, and nothing in that where it has none.
    pub(super) fn document(&mut self, path: &str, cx: &mut Context<Self>) -> Document {
        let (home, allowed) = (self.computer.home.as_deref(), folders::allowed(cx));
        if self.folders.contains(path) || !may_be_seen(path, home, allowed) {
            return Some(None);
        }
        let known = |(of, _): &(String, Document)| of == path;
        if let Some((_, document)) = self.icons.documents.iter().find(|one| known(one)) {
            return document.clone();
        }
        if self.icons.documents.len() == DOCUMENTS {
            let (_, old) = self.icons.documents.remove(0);
            if let Some(old) = old.flatten() {
                cx.drop_image(old, None);
            }
        }
        self.icons.documents.push((path.to_owned(), None));
        let (draws, path) = (self.computer.document, path.to_owned());
        cx.spawn(async move |this, cx| {
            let of = path.clone();
            let drawn = cx
                .background_spawn(async move {
                    let drawn = draws(Path::new(&of), DOCUMENT)?;
                    Some(Arc::new(crate::media::render(drawn)))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut all = this.icons.documents.iter_mut();
                if let Some((_, document)) = all.find(|(of, _)| *of == path) {
                    *document = Some(drawn);
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }

    /// A page as it was seen last, or its site's letter in its colour.
    pub(super) fn page_face(&mut self, found: &Found, cx: &mut Context<Self>) -> Face {
        let url = found.url.clone().unwrap_or_default();
        let site = crate::media::site(&url).unwrap_or_else(|| found.name.clone());
        let letter = Face::Letter {
            name: site.into(),
            tint: self.site_tint(&url, cx),
        };
        match (self.seen(found, cx), self.icons.came(&url)) {
            (Some(picture), Some(name)) => Face::Came {
                picture,
                name,
                over: Box::new(letter),
            },
            (Some(picture), None) => Face::Seen(picture),
            (None, _) => letter,
        }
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
        page: &Found,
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
        if !self.icons.pages.contains_key(&url) {
            self.icons.pages.insert(url.clone(), false);
            let there = self.around.find_picture(&url, cx);
            cx.spawn(async move |this, cx| {
                let there = there.await;
                let _ = this.update(cx, |this, cx| {
                    this.icons.pages.insert(url.clone(), true);
                    if there {
                        this.icons.came.insert(url);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        None
    }
}

#[test]
#[cfg(target_os = "macos")]
fn no_name_that_is_typed_makes_the_system_ask() {
    let home = Some(Path::new("/Users/maya"));
    let may = |path| may_be_seen(path, home, &[]);
    assert!(may("/Users/maya/Boat/Lease.pdf"));
    for path in [
        "/Users/maya/Documents/Lease.pdf",
        "/Users/maya/Downloads/a/Lease.pdf",
        "/Users/maya/Desktop/Lease.pdf",
        "/Users/maya",
        "/Users/tom/Boat/Lease.pdf",
        "/Volumes/Old/Lease.pdf",
    ] {
        assert!(!may(path), "{path}");
    }
    assert!(!may_be_seen("/Users/maya/Boat/Lease.pdf", None, &[]));
    // What was allowed is one folder, and no other.
    let may = |path| may_be_seen(path, home, &[Folder::Documents]);
    assert!(may("/Users/maya/Documents/Lease.pdf"));
    assert!(!may("/Users/maya/Downloads/a/Lease.pdf"));
    assert!(!may("/Users/tom/Documents/Lease.pdf"));
}
