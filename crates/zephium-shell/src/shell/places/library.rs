//! What history, downloads and bookmarks have in common: they are found by
//! the words a person remembers, by a day and by a site, and what is found in
//! one can be looked for in the others.

use std::future::Future;
use std::sync::Arc;

use gpui::{App, Context, RenderImage, SharedString, Window};
use zephium_host::contract::{Ask, PAGE_WIDE};
use zephium_host::downloads::files::Face;

use crate::media::Cache;
use crate::model::{CardId, Intent, Open, Origin};
use crate::shell::search::reads::{beside, shown_at, SHOWN};
use crate::shell::Shell;

/// Pictures of pages and files, as long as one of the three is open.
const ROOM: usize = 48 << 20;
/// A small picture of a page, on its folder.
const SMALL: u32 = 200;
/// A file beside its name, and one that stands for itself.
const FACE: u32 = 128;
const LARGE: u32 = 640;
/// So little further down a page still shows its top.
const TOP: i32 = 64;

/// What stands for a page or a file.
#[derive(Clone)]
pub(in crate::shell) enum Seen {
    Coming,
    None,
    /// The file is no longer where it was saved.
    Gone,
    Picture(Arc<RenderImage>),
    Icon(Arc<RenderImage>),
}

impl Seen {
    fn image(&self) -> Option<&Arc<RenderImage>> {
        match self {
            Self::Picture(image) | Self::Icon(image) => Some(image),
            _ => None,
        }
    }
    pub fn picture(&self) -> Option<Arc<RenderImage>> {
        self.image().cloned()
    }
}

/// The first page of a paper is known by its top, all else by its middle.
fn top_of(image: &image::RgbaImage) -> image::RgbaImage {
    let (wide, high) = image.dimensions();
    let shown = (wide * 5 / 8).clamp(1, high.max(1));
    let down = if high > wide { 0 } else { (high - shown) / 2 };
    image::imageops::crop_imm(image, 0, down, wide, shown).to_image()
}

type Key = (SharedString, bool);

#[derive(Default)]
pub(super) struct Library {
    /// The page that was opened from here last.
    opened: Option<CardId>,
    seen: Cache<Key, Seen, ROOM>,
    /// Counted up when all is let go: what was on its way then is not kept.
    turn: usize,
}

fn release(cx: &mut App) -> impl FnMut(Seen) + '_ {
    |old| {
        if let Some(image) = old.image() {
            cx.drop_image(image.clone(), None);
        }
    }
}

#[cfg(test)]
impl Shell {
    /// A file as the system would show it.
    pub(in crate::shell) fn pretend_face(&mut self, id: &str, image: RenderImage, icon: bool) {
        let image = Arc::new(image);
        let seen = if icon {
            Seen::Icon(image)
        } else {
            Seen::Picture(image)
        };
        let library = &mut self.everyday.library;
        for large in [false, true] {
            let key = (SharedString::from(id.to_owned()), large);
            library.seen.insert(key, seen.clone(), 0, drop);
        }
    }

    pub(in crate::shell) fn pretend_filter(&mut self, site: &str, month: bool) {
        let today = self.today();
        for list in &mut self.everyday.lists {
            list.site = Some(SharedString::from(site.to_owned())).filter(|s| !s.is_empty());
            list.month = month.then_some(today);
        }
    }

    pub(in crate::shell) fn list_plainly(&mut self, of: super::listed::Of, cx: &mut Context<Self>) {
        self.listed_mut(of).plain = true;
        cx.notify();
    }

    pub(in crate::shell) fn skip_start(&mut self) {
        self.everyday.start = None;
    }

    pub(in crate::shell) fn run_to_end(&mut self, cx: &mut Context<Self>) -> usize {
        let rows = self.everyday.lines.borrow().len();
        let list = &self.listed(super::listed::Of::History).list;
        list.scroll_to_reveal_item(rows.saturating_sub(1));
        cx.notify();
        rows
    }

    /// How long all that was read takes to be put in lines again.
    pub(in crate::shell) fn time_lines(&mut self) -> (usize, std::time::Duration) {
        let began = std::time::Instant::now();
        let rows = self.everyday.lines.get_mut().again();
        (rows, began.elapsed())
    }
}

fn no_wider(image: image::RgbaImage, most: u32) -> image::RgbaImage {
    let (wide, high) = image.dimensions();
    match wide > most {
        true => image::imageops::thumbnail(&image, most, (high * most / wide).max(1)),
        false => image,
    }
}

impl Shell {
    pub(super) fn leave_library(&mut self, cx: &mut Context<Self>) {
        let library = &mut self.everyday.library;
        library.turn += 1;
        library.seen.drain().for_each(release(cx));
    }

    /// What is known of the picture. It is read when it is first drawn.
    fn seen_as<F>(
        &mut self,
        key: Key,
        read: impl FnOnce(&Self) -> F,
        cx: &mut Context<Self>,
    ) -> Seen
    where
        F: Future<Output = Seen> + Send + 'static,
    {
        if let Some(seen) = self.everyday.library.seen.get(&key) {
            return seen.clone();
        }
        let turn = self.everyday.library.turn;
        let read = read(self);
        let seen = &mut self.everyday.library.seen;
        seen.insert(key.clone(), Seen::Coming, 0, release(cx));
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.everyday.library.turn != turn {
                    return;
                }
                let bytes = found.image().map_or(0, |image| {
                    let size = image.size(0);
                    size.width.0 as usize * size.height.0 as usize * 4
                });
                let seen = &mut this.everyday.library.seen;
                seen.insert(key, found, bytes, release(cx));
                cx.notify();
            });
        })
        .detach();
        Seen::Coming
    }

    /// The picture of a page they have, as it was last seen, `small` where
    /// several lie together.
    pub(in crate::shell) fn kept_picture(
        &mut self,
        url: &str,
        small: bool,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let address = url.to_owned();
        let read = move |s: &Self| {
            // No larger than it is drawn: a wall shows many at once.
            let wide = if small { SMALL } else { LARGE };
            let read = s.store.link.page_picture(address, wide);
            async move {
                let Some(mut image) = read.await else {
                    return Seen::None;
                };
                // The top of it, in the shape of a tile.
                let (wide, high) = image.dimensions();
                let high = high.min(wide * 5 / 8).max(1);
                image = image::imageops::crop_imm(&image, 0, 0, wide, high).to_image();
                Seen::Picture(Arc::new(crate::media::render(image)))
            }
        };
        self.seen_as((SharedString::from(url.to_owned()), small), read, cx)
            .picture()
    }

    /// The first picture of what was searched for.
    pub(in crate::shell) fn found_picture(
        &mut self,
        card: CardId,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let read = move |s: &Self| {
            let read = s.store.link.found_pictures(card);
            async move {
                match read.await.into_iter().next() {
                    Some((.., image)) => {
                        let image = crate::media::render(no_wider(image, SMALL));
                        Seen::Picture(Arc::new(image))
                    }
                    None => Seen::None,
                }
            }
        };
        self.seen_as((format!("found {card}").into(), true), read, cx)
            .picture()
    }

    /// It has another picture now, which is read when it is drawn again.
    pub(super) fn forget_picture_of(&mut self, url: &str, cx: &mut Context<Self>) {
        for small in [false, true] {
            let key = (SharedString::from(url.to_owned()), small);
            if let Some(old) = self.everyday.library.seen.remove(&key) {
                release(cx)(old);
            }
        }
        cx.notify();
    }

    /// The file as the system shows it, `large` where it stands for itself.
    pub(in crate::shell) fn file_face(
        &mut self,
        id: &SharedString,
        large: bool,
        cx: &mut Context<Self>,
    ) -> Seen {
        let file = id.to_string();
        let read = move |s: &Self| {
            let read = s.store.link.face_of(file, if large { LARGE } else { FACE });
            async move {
                let drawn = |image: Arc<image::RgbaImage>| {
                    let image = Arc::try_unwrap(image).unwrap_or_else(|image| (*image).clone());
                    Arc::new(crate::media::render(image))
                };
                match read.await {
                    Face::Picture(image) if large => Seen::Picture(drawn(Arc::new(top_of(&image)))),
                    Face::Picture(image) => Seen::Picture(drawn(image)),
                    Face::Icon(image) => Seen::Icon(drawn(image)),
                    Face::Unknown => Seen::None,
                    Face::Gone => Seen::Gone,
                }
            }
        };
        self.seen_as((id.clone(), large), read, cx)
    }

    /// What an agent brought back, as it looks.
    pub(super) fn result_picture(
        &mut self,
        run: crate::model::ResourceId,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let state = &self.store.state.attention;
        let came = state.outcomes.get(&run).or(state.past.get(&run));
        let came = came.filter(|came| came.picture.is_some() || !came.shows.is_empty())?;
        let (is_kept, shows) = (came.picture.is_some(), came.shows.clone());
        let read = move |s: &Self| {
            let kept = is_kept.then(|| s.store.link.outcome_picture(run));
            let reader = s.pages.borrow().search_pictures();
            async move {
                let bytes = match kept {
                    Some(read) => read.await.ok(),
                    None => beside(SHOWN, async move { shown_at(&reader?, &shows).await }).await,
                };
                match bytes.and_then(|bytes| crate::media::pixels(&bytes, LARGE)) {
                    Some(image) => Seen::Picture(Arc::new(crate::media::render(top_of(&image)))),
                    None => Seen::None,
                }
            }
        };
        self.seen_as((format!("run {run}").into(), true), read, cx)
            .picture()
    }

    /// Lets the pictures go once no place shows any.
    pub(super) fn leave_pictures(&mut self, cx: &mut Context<Self>) {
        use super::Panel::{Bookmarks, Downloads, History, Tasks};
        let shown = [History, Bookmarks, Downloads].into_iter();
        if !shown.chain([Tasks]).any(|panel| self.in_sight(panel)) {
            self.leave_library(cx);
        }
    }

    pub(in crate::shell) fn forget_site_pictures(&mut self, site: String, cx: &mut Context<Self>) {
        self.everyday.library.seen.retain(
            |(url, _)| {
                !crate::media::site(url)
                    .is_some_and(|host| zephium_core::time::site_covers(&site, &host))
            },
            release(cx),
        );
        let forget = self.store.link.forget_site_pictures(site);
        cx.spawn(async move |_, _| forget.await).detach();
    }

    /// A page of the workspace was drawn, and this is its picture.
    pub(in crate::shell) fn picture_kept(
        &self,
        id: CardId,
        bytes: impl AsRef<[u8]> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let canvas = &self.store.state.canvas;
        if self.store.link.private || canvas.bindings.anonymous.contains(&id) {
            return;
        }
        let page = self.store.state.pages.cards.get(&id);
        let page = page.filter(|page| !page.loading && !page.failed && !page.url.is_empty());
        let Some(url) = page.map(|page| page.url.clone()) else {
            return;
        };
        let key = SharedString::from(url.clone());
        let before = self.store.link.page_picture(url.clone(), SMALL);
        let kept = self
            .store
            .link
            .keep_page_picture(url, move || crate::media::pixels(bytes.as_ref(), PAGE_WIDE));
        // Not one of a site's own question, nor one that may be. The next is
        // taken when they leave the page, which is after they have answered it.
        let clear = self.pages.borrow().clear_at(id);
        cx.spawn(async move |this, cx| {
            let Some(clear) = clear else { return };
            let Some(down) = clear.await.ok().flatten() else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                this.board.borrow_mut().media.set_clear(id, true);
            });
            // One knows a page by its top. Further down it is only kept as
            // long as there is nothing better.
            if down > TOP && before.await.is_some() {
                return;
            }
            if kept.await {
                let _ = this.update(cx, |this, cx| {
                    this.forget_picture_of(&key, cx);
                    this.cover_again(id, cx);
                });
            }
        })
        .detach();
    }

    /// Goes to the page where it is open already, or opens it where the
    /// person was in it last. Pages looked at one after the other from the
    /// same list take one place.
    pub(super) fn visit_address(
        &mut self,
        url: String,
        title: String,
        new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !zephium_core::product::valid_url(&url) {
            return self.notice("This address can’t be opened", cx);
        }
        let pages = &self.store.state.pages.cards;
        let open = self
            .cards()
            .iter()
            .map(|card| card.id)
            .find(|id| pages.get(id).is_some_and(|page| page.url == url));
        if let Some(card) = open.filter(|_| !new) {
            self.touch(card);
            return self.open_card(card, w, cx);
        }
        let position = self.store.link.position_of(url.clone());
        cx.spawn_in(w, async move |this, cx| {
            let at = position.await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.store.link.sealed() {
                    return;
                }
                let front = this.front_card();
                let last = this.everyday.library.opened;
                if let Some(id) = last.filter(|id| !new && front == Some(*id))
                    && this.pages.borrow_mut().navigate(id, &url)
                {
                    if let Some(at) = at {
                        this.pages.borrow().return_to(id, url, at);
                    }
                    this.show_panel(None, cx);
                    this.return_focus(w, cx);
                    return;
                }
                let page = Intent::Open {
                    content: Open::Page {
                        url: url.clone(),
                        title,
                    },
                    origin: Origin::Field,
                };
                this.then(Ask::Edit(page), move |this, done, w, cx| {
                    let Some(card) = done.and_then(|done| done.card) else {
                        return this.notice("Couldn’t open this page. Try again.", cx);
                    };
                    if let Some(at) = at {
                        this.pages.borrow().return_to(card, url, at);
                    }
                    this.everyday.library.opened = Some(card);
                    this.touch(card);
                    this.open_card(card, w, cx);
                });
            });
        })
        .detach();
    }
}
