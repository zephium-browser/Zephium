//! The page in front: what is done with it, how it comes, and what stands
//! beside its address.

mod beside;
mod document;
mod find;
mod reading;
pub(super) mod screen;
mod site;
pub(super) mod talk;
mod tiles;

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    Anchor, AnyElement, ClipboardItem, Context, IntoElement, ParentElement, Pixels, Styled, Task,
};
use zephium_core::zoom;
pub(super) use zephium_host::page_tools::{PageAsk, PageState as Tools};
use zephium_ui::movement::between;
use zephium_ui::parts::{Body, Button, ButtonSize, Menu, MenuItem, Name, Opens, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use super::flow::FlowIntent;
use super::Shell;
use crate::model::{CardId, CardKind};

/// A page that is there sooner than this shows no loading at all.
const SOON: f32 = 0.12;
/// After this the light hardly moves, and the window may rest.
const LATE: f32 = 9.;

#[derive(Default)]
pub(super) struct Front {
    file_task: Option<Task<()>>,
    close_task: Option<Task<()>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub check_menu: usize,
    pub(super) card: Option<CardId>,
    follows: Option<Task<()>>,
    pub tools: Arc<Tools>,
    /// A citation waiting for this front page's document and presentation.
    pub(super) passage: Option<(String, String)>,
    coming: Coming,
    pub(super) find: Option<find::Find>,
    site: site::Site,
    read: reading::Read,
    pub talk: Option<talk::Talk>,
    pub beside: Option<beside::Beside>,
    sides: beside::Sides,
    /// The field's way to the side it belongs to.
    field: beside::Way,
}

/// How far a page seems to have come. Its engine only says when it begins and
/// when it is there.
#[derive(Default)]
struct Coming {
    since: Option<Instant>,
    /// When it was there, and how far the light had come.
    came: Option<(Instant, f32)>,
}

impl Coming {
    fn way(since: Instant, now: Instant) -> f32 {
        let t = now.duration_since(since).as_secs_f32();
        0.08 + 0.84 * (1. - (-t / motion::coming().as_secs_f32()).exp())
    }

    /// How far the light is, how strong, and whether it still moves.
    fn step(&mut self, loading: bool, now: Instant, reduce: bool) -> Option<(f32, f32, bool)> {
        if loading {
            self.came = None;
            let since = *self.since.get_or_insert(now);
            let t = now.duration_since(since).as_secs_f32();
            let strong = between(t, SOON, SOON * 2.);
            return Some(if reduce {
                (1., strong * 0.5, t < SOON * 2.)
            } else {
                (Self::way(since, now), strong, t < LATE)
            });
        }
        if let Some(since) = self.since.take()
            && now.duration_since(since).as_secs_f32() > SOON
        {
            self.came = Some((now, Self::way(since, now)));
        }
        let (at, from) = self.came?;
        let t = now.duration_since(at).as_secs_f32() / motion::came().as_secs_f32();
        if t >= 1. || reduce {
            self.came = None;
            return None;
        }
        let part = from + (1. - from) * between(t, 0., 0.5);
        Some((part, 1. - between(t, 0.5, 1.), true))
    }
}

/// What stays at the end of a page's line: first the figures and what was
/// pinned give way, then the buttons. That a page is not secure is always said.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(in crate::shell) enum Kept {
    All,
    Main,
    Warning,
}

impl Shell {
    /// Follows what is done with the page in front, for as long as it is.
    pub(super) fn follow_page(&mut self, cx: &mut Context<Self>) {
        let id = self.open_page_id();
        if self.front.card != id {
            // What moves goes on moving, whichever page the person is in.
            let was = std::mem::take(&mut self.front);
            self.front = Front {
                card: id,
                beside: was.beside,
                sides: was.sides,
                field: was.field,
                file_task: was.file_task,
                close_task: was.close_task,
                ..Default::default()
            };
        }
        self.find_passage(cx);
        let Some(id) = id.filter(|_| self.front.follows.is_none()) else {
            return;
        };
        let Some(mut feed) = self.pages.borrow().tools(id) else {
            return;
        };
        self.front.tools = feed.borrow_and_update().clone();
        self.find_watch(cx);
        self.find_passage(cx);
        if self.front.talk.is_some() {
            self.refresh_talk(cx);
        }
        self.front.follows = Some(cx.spawn(async move |this, cx| {
            while feed.changed().await.is_ok() {
                let tools = feed.borrow_and_update().clone();
                let told = this.update(cx, |this, cx| this.take_tools(tools, cx));
                if told.is_err() {
                    return;
                }
            }
            // The page was put away; the next one has tools of its own.
            let _ = this.update(cx, |this, cx| {
                this.front.follows = None;
                this.front.passage = None;
                cx.notify();
            });
        }));
    }

    fn take_tools(&mut self, tools: Arc<Tools>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.front.tools, tools);
        self.find_watch(cx);
        self.find_passage(cx);
        if self.front.talk.is_some()
            && (old.epoch != self.front.tools.epoch || self.front.tools.needs_about())
        {
            self.refresh_talk(cx);
        }
        let error = self.front.tools.error;
        if let Some(words) = error.filter(|e| old.error != Some(e)) {
            self.notice(words, cx);
        }
        cx.notify();
    }

    /// Asks something of the page in front.
    pub(super) fn ask_page(&mut self, ask: PageAsk, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.open_page_id() else {
            self.notice("Open a page first.", cx);
            return false;
        };
        if matches!(ask, PageAsk::Save) && self.local_pdf(id) {
            return self.save_pdf(id, cx);
        }
        let asked = self.pages.borrow().ask_page(id, ask);
        if let Err(words) = asked {
            self.notice(words, cx);
        }
        cx.notify();
        asked.is_ok()
    }

    pub(in crate::shell) fn mute(&mut self, id: CardId, muted: bool, cx: &mut Context<Self>) {
        if let Some(app) = self.store.state.canvas.app(id).map(|page| page.app) {
            self.enqueue(crate::model::Ask::App(
                zephium_core::product::AppAction::Mute(app, muted),
            ));
        } else if !self.pages.borrow_mut().mute(id, muted) {
            self.notice("The sound couldn’t be changed. Try again.", cx);
        }
        cx.notify();
    }

    pub(super) fn copy_link(&mut self, cx: &mut Context<Self>) {
        let url = self.open_page_id().and_then(|id| self.page_address(id));
        match url {
            Some(url) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url));
                self.say(Sign::Link, "Link copied", None, cx);
            }
            None => self.notice("Open a page first, then copy its link.", cx),
        }
    }

    pub(super) fn page_address(&self, id: CardId) -> Option<String> {
        if self.local_pdf(id) {
            return None;
        }
        let shown = self.page_state(id).map(|p| p.url.clone());
        shown
            .filter(|url| !url.is_empty())
            .or_else(|| self.store.address(id).map(str::to_owned))
    }

    // Size ---------------------------------------------------------------------

    fn usual_zoom(&self) -> u16 {
        let view = self.everyday.view.as_ref();
        view.map_or(zoom::DEFAULT_PERCENT, |v| v.settings.value.zoom())
    }

    pub(super) fn page_zoom(&self) -> u16 {
        self.front.tools.zoom.unwrap_or_else(|| self.usual_zoom())
    }

    /// Larger, smaller or as usual: the page in front, else the canvas.
    pub(super) fn zoom_keys(&mut self, larger: Option<bool>, cx: &mut Context<Self>) {
        if self.open_page_id().is_none() {
            return match larger {
                Some(true) => self.zoom_by(1.25, cx),
                Some(false) => self.zoom_by(0.8, cx),
                None => self.show_all(cx),
            };
        }
        self.zoom_page(larger, cx);
    }

    fn zoom_page(&mut self, larger: Option<bool>, cx: &mut Context<Self>) {
        let ask = match larger {
            Some(up) => PageAsk::ZoomStep(up),
            None => PageAsk::ResetZoom,
        };
        self.ask_page(ask, cx);
    }

    // Its line -----------------------------------------------------------------

    /// The light along the field while the page comes.
    pub(super) fn page_coming(
        &mut self,
        window: &mut gpui::Window,
        cx: &Context<Self>,
    ) -> Option<(f32, f32)> {
        let id = self.open_page_id();
        let loading = id.is_some_and(|id| {
            self.page_state(id).is_some_and(|p| p.loading)
                && !self.store.state.canvas.cards.is_empty()
        });
        let (now, reduce) = (cx.background_executor().now(), self.reduce());
        let (part, strong, moving) = self.front.coming.step(loading, now, reduce)?;
        if moving {
            window.request_animation_frame();
        }
        Some((part, strong))
    }

    /// How wide what stands at the end of the line is.
    pub(super) fn page_end_wide(&self, kept: Kept, cx: &gpui::App) -> Pixels {
        let Some(id) = self.open_page_id() else {
            return Pixels::ZERO;
        };
        let small = size::control_s() + space::s2();
        let words = |words: String| {
            Name::seen(&words.into(), text::label(), Pixels::MAX, cx).1 + size::pad_s().1 * 2.
        };
        let percent = self.page_zoom();
        let zoom = || words(format!("{percent}%")) + space::s2();
        let whole = kept < Kept::Warning;
        if self.local_pdf(id) {
            return if whole { zoom() } else { Pixels::ZERO };
        }
        let mut wide = Pixels::ZERO;
        if self
            .page_address(id)
            .is_some_and(|url| !site::unread_by_others(&url))
        {
            wide += words("Not secure".into());
        }
        if kept == Kept::All && percent != self.usual_zoom() {
            wide += zoom();
        }
        if whole {
            let sounds = self.page_state(id).is_some_and(|p| p.audible || p.muted);
            wide += small * (1. + f32::from(u8::from(sounds)));
        }
        wide
    }

    /// What stands at the end of the address: only what is so now, and the one
    /// place for what belongs to the site.
    pub(super) fn page_end(&mut self, kept: Kept, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.open_page_id()?;
        if self.local_pdf(id) {
            return (kept < Kept::Warning).then(|| {
                Button::new("pdf-zoom", format!("{}%", self.page_zoom()))
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, |s, _, cx| s.zoom_page(None, cx)))
                    .into_any_element()
            });
        }
        let url = self.page_address(id)?;
        let look = cx.look();
        let (audible, muted) = self
            .page_state(id)
            .map_or((false, false), |p| (p.audible, p.muted));
        let sound = (audible || muted).then(|| {
            let (sign, name) = if muted {
                (Sign::SoundOff, "Turn the sound on")
            } else {
                (Sign::Sound, "Turn the sound off")
            };
            Button::icon("page-sound", sign, name)
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, move |this, _, cx| {
                    this.mute(id, !muted, cx);
                }))
        });
        let percent = self.page_zoom();
        let zooms = kept == Kept::All && percent != self.usual_zoom();
        let zoomed = zooms.then(|| {
            Button::new("page-zoom", format!("{percent}%"))
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, |this, _, cx| this.zoom_page(None, cx)))
        });
        let open = (!site::unread_by_others(&url)).then(|| {
            gpui::div()
                .flex_none()
                .px(space::s4())
                .step(text::small())
                .text_color(look.status.wait.text)
                .child("Not secure")
        });
        let whole = kept < Kept::Warning;
        let site = whole.then(|| self.site_button(id, &url, cx));
        Some(
            gpui::div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s2())
                .children(open)
                .children(zoomed)
                .children(sound.filter(|_| whole))
                .children(site)
                .into_any_element(),
        )
    }

    /// Everything else that can be done with the page.
    pub(super) fn page_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let item = |id, name, sign, command: &str| self.menu_command(id, name, sign, command);
        let ask = |make: fn() -> PageAsk| {
            self.on_shell(cx, move |this, _, cx| {
                this.ask_page(make(), cx);
            })
        };
        let can_fill = zephium_host::passwords::FORMS
            && !self.keeps_no_passwords()
            && self
                .open_page_id()
                .is_some_and(|id| self.store.link.sign_in_site(id).is_some());
        let own = self.own_page().is_some();
        let local = self.open_page_id().is_some_and(|id| self.local_pdf(id));
        let pdf = self.open_page_id().is_some_and(|id| self.is_pdf(id));
        let mut read = vec![
            MenuItem::new("page-talk", "Ask about this page")
                .sign(Sign::Agent)
                .keys(if cfg!(target_os = "macos") {
                    "⌥⌘P"
                } else {
                    "Ctrl Alt P"
                })
                .on_press(self.on_shell(cx, |s, w, cx| s.open_talk(w, cx))),
            item("page-watch", "Watch this", Sign::Show, "")
                .disabled(
                    self.open_page_id()
                        .and_then(|id| self.watchable(id))
                        .is_none(),
                )
                .on_press(self.on_shell(cx, |s, w, cx| {
                    if let Some(id) = s.open_page_id() {
                        s.watch_card(id, "this changes", None, w, cx)
                    }
                })),
            item("page-find", "Find in page", Sign::Search, "find.show")
                .on_press(self.on_shell(cx, |this, window, cx| this.find_words(window, cx))),
            item("page-read", "Reader", Sign::Answer, "page.reader")
                .disabled(self.store.link.private)
                .on_press(self.on_shell(cx, |this, _, cx| this.read_page(cx))),
            item(
                "page-password",
                "Fill in a password…",
                Sign::Key,
                "page.autofillPassword",
            )
            .disabled(!can_fill)
            .on_press(self.on_shell(cx, |this, window, cx| {
                if let Some(id) = this.open_page_id() {
                    this.choose_password(id, window, cx);
                }
            })),
            item("page-pip", "Picture in picture", Sign::Pip, "")
                .on_press(ask(|| PageAsk::PictureInPicture)),
            self.beside_item(cx).keys(self.shortcut("split.choose")),
        ];
        let mut keep = vec![
            item("page-link", "Copy link", Sign::Link, "page.copyLink")
                .on_press(self.on_shell(cx, |this, _, cx| this.copy_link(cx))),
            item(
                "page-keep",
                "Bookmark this page",
                Sign::Bookmark,
                "bookmark.add",
            )
            .on_press(self.on_shell(cx, |this, _, cx| this.keep_page(cx))),
            item(
                "page-save",
                if pdf {
                    "Save a copy…"
                } else {
                    "Save page…"
                },
                Sign::Download,
                "page.save",
            )
            .on_press(ask(|| PageAsk::Save)),
            item("page-print", "Print…", Sign::Print, "page.print")
                .on_press(ask(|| PageAsk::Print)),
        ];
        let pointing = self.flow.grab.is_some() || self.connected.workflow.pointing;
        let flow = |intent: FlowIntent| {
            self.on_shell(cx, move |s, _, cx| s.flow_intent(intent.clone(), cx))
        };
        let mut take = vec![
            MenuItem::new("page-grab", "Take a piece of this page")
                .sign(Sign::Crop)
                .disabled(pointing)
                .on_press(flow(FlowIntent::Grab)),
            MenuItem::new("page-record", "Record a workflow here")
                .sign(Sign::Record)
                .disabled(pointing || self.flow.recorder.is_some())
                .on_press(flow(FlowIntent::Record)),
        ];
        let mut under = vec![
            item("page-inspect", "Inspector", Sign::Code, "page.devtools").on_press(self.on_shell(
                cx,
                |s, _, _| {
                    if let Some(id) = s.open_page_id() {
                        s.pages.borrow().inspect(id)
                    }
                },
            )),
            item(
                "page-hard-reload",
                "Reload without cache",
                Sign::Reload,
                "nav.hardReload",
            )
            .on_press(self.on_shell(cx, |s, w, cx| {
                if let Some(id) = s.open_page_id() {
                    s.reload_page(id, true, w, cx)
                }
            })),
            item("page-source", "View source", Sign::Code, "page.viewSource")
                .on_press(self.on_shell(cx, |this, _, cx| this.read_source(cx))),
        ];
        if own {
            // What is made for sites has no place on an extension's page.
            read = read.drain(..).skip(2).collect();
            read.drain(1..4);
            keep.drain(..3);
        }
        if pdf && !own {
            read = vec![
                read.remove(2),
                item("document-in", "Zoom in", Sign::Add, "zoom.in")
                    .on_press(ask(|| PageAsk::ZoomStep(true))),
                item("document-out", "Zoom out", Sign::Minus, "zoom.out")
                    .on_press(ask(|| PageAsk::ZoomStep(false))),
                item("document-reset", "Actual size", Sign::Page, "zoom.reset")
                    .on_press(ask(|| PageAsk::Zoom(100))),
            ];
            take.clear();
            if local {
                keep.drain(..2);
                keep.push(
                    MenuItem::new(
                        "document-reveal",
                        if cfg!(windows) {
                            "Show in Explorer"
                        } else {
                            "Show in Finder"
                        },
                    )
                    .sign(Sign::Folder)
                    .on_press(self.on_shell(cx, |s, _, cx| s.reveal_pdf(cx))),
                );
                under.clear();
            }
        }
        let menu = Menu::new("page-menu", size::menu_wide())
            .group(read)
            .group(take)
            .group(keep)
            .group(under);
        let more = Opens::new(
            "page-more-opens",
            |open, key| {
                Button::icon("page-more", Sign::More, "Page actions")
                    .on(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::TopRight);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let more = more.asked(self.front.check_menu);
        more.into_any_element()
    }

    /// Other pages here that could stand beside this one, last used first.
    fn other_pages(&self) -> Vec<CardId> {
        let taken = [
            self.place.card(),
            self.front.beside.as_ref().map(|b| b.card),
        ];
        let page = |id: &CardId| {
            !taken.contains(&Some(*id))
                && matches!(self.card(*id).map(|c| &c.kind), Some(CardKind::Page(_)))
        };
        let rest = self.cards().iter().map(|c| c.id);
        let mut pages: Vec<CardId> = Vec::new();
        for id in self.recent.iter().copied().chain(rest).filter(page) {
            if !pages.contains(&id) {
                pages.push(id);
            }
        }
        pages.truncate(8);
        pages
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Shows the page in front as its engine would report it, to look at.
    pub fn pretend_page(
        &mut self,
        id: CardId,
        page: zephium_host::contract::PageState,
        tools: Tools,
        cx: &mut Context<Self>,
    ) {
        let state = Arc::make_mut(&mut self.store.state);
        Arc::make_mut(&mut state.pages)
            .cards
            .insert(id, Arc::new(page));
        self.front.tools = Arc::new(tools);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_light_only_goes_forward_and_ends() {
        let mut coming = Coming::default();
        let start = Instant::now();
        let at = |s: f32| start + Duration::from_secs_f32(s);
        let (first, unseen, _) = coming.step(true, at(0.), false).unwrap_or_default();
        assert_eq!(unseen, 0.);
        let (later, strong, moving) = coming.step(true, at(3.), false).unwrap_or_default();
        assert!(later > first && later < 1. && strong == 1. && moving);
        let (end, ..) = coming.step(false, at(3.2), false).unwrap_or_default();
        assert!(end >= later);
        assert!(coming.step(false, at(5.), false).is_none());
        // One that was there at once never shows.
        coming.step(true, at(6.), false);
        assert!(coming.step(false, at(6.05), false).is_none());
    }
}
