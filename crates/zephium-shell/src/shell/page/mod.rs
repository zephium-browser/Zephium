//! The page in front: what is done with it, how it comes, and what stands
//! beside its address.

mod beside;
mod find;
mod reading;
pub(super) mod screen;
mod site;
mod talk;
mod tiles;

use std::sync::Arc;
use std::time::Instant;

use gpui::{Anchor, AnyElement, ClipboardItem, Context, IntoElement, ParentElement, Styled, Task};
use zephium_core::zoom;
pub(super) use zephium_host::page_tools::{PageAsk, PageState as Tools};
use zephium_ui::movement::between;
use zephium_ui::parts::{Body, Button, ButtonSize, Menu, MenuItem, Opens, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use super::Shell;
use crate::model::{CardId, CardKind};

/// A page that is there sooner than this shows no loading at all.
const SOON: f32 = 0.12;
/// After this the light hardly moves, and the window may rest.
const LATE: f32 = 9.;

#[derive(Default)]
pub(super) struct Front {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub check_menu: usize,
    pub(super) card: Option<CardId>,
    follows: Option<Task<()>>,
    exit: Option<Task<()>>,
    video: Option<Task<()>>,
    video_epoch: Option<u64>,
    menu_open: bool,
    pinch: f32,
    pub tools: Arc<Tools>,
    coming: Coming,
    find: Option<find::Find>,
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

impl Shell {
    pub(crate) fn page_exit(
        &mut self,
        id: CardId,
        pinch: bool,
        w: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_page_id() != Some(id)
            || !matches!(self.place, super::Place::Open(_))
            || !matches!(self.screen, screen::Screen::Free)
            || self.places.open.is_some()
            || self.front.menu_open
            || self.front.talk.is_some()
            || self.hiding.is_some()
        {
            return;
        }
        if pinch {
            return self.go_back(w, cx);
        }
        let epoch = self.front.tools.epoch;
        let Some(answer) = self.pages.borrow().check_chrome(id, epoch, true) else {
            return;
        };
        let at = Instant::now();
        self.front.exit = Some(cx.spawn_in(w, async move |owner, cx| {
            if answer.await == Ok(true) && at.elapsed() < motion::page_key() {
                let _ = owner.update_in(cx, |s, w, cx| {
                    if s.open_page_id() == Some(id)
                        && s.front.tools.epoch == epoch
                        && s.front.tools.presented
                        && s.pages.borrow().has_keyboard(id, w, cx)
                        && matches!(s.screen, screen::Screen::Free)
                        && s.places.open.is_none()
                        && s.front.talk.is_none()
                        && !s.front.menu_open
                    {
                        s.escape(w, cx);
                    }
                });
            }
        }));
    }

    pub(super) fn pinch_page(
        &mut self,
        e: &gpui::PinchEvent,
        w: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.open_page_id() else {
            return;
        };
        if matches!(e.phase, gpui::TouchPhase::Started) {
            self.front.pinch = 0.;
        }
        self.front.pinch += e.delta;
        if self.front.pinch < -0.18 {
            self.front.pinch = 0.;
            self.page_exit(id, true, w, cx)
        }
    }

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
                ..Default::default()
            };
        }
        let Some(id) = id.filter(|_| self.front.follows.is_none()) else {
            return;
        };
        let Some(mut feed) = self.pages.borrow().tools(id) else {
            return;
        };
        self.front.tools = feed.borrow_and_update().clone();
        self.find_watch(cx);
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
                cx.notify();
            });
        }));
    }

    fn take_tools(&mut self, tools: Arc<Tools>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.front.tools, tools);
        self.find_watch(cx);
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
        let asked = self.pages.borrow().ask_page(id, ask);
        if let Err(words) = asked {
            self.notice(words, cx);
        }
        cx.notify();
        asked.is_ok()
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

    fn page_address(&self, id: CardId) -> Option<String> {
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

    fn page_zoom(&self) -> u16 {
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
            Some(up) => PageAsk::Zoom(zoom::step(self.page_zoom(), up)),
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

    /// What stands at the end of the address: only what is so now, and the one
    /// place for what belongs to the site.
    pub(super) fn page_end(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.open_page_id()?;
        let url = self.page_address(id)?;
        let look = cx.look();
        let audible = self.page_state(id).is_some_and(|p| p.audible);
        let muted = self.front.tools.requested_mute == Some(true);
        let sound = (audible || muted).then(|| {
            let (sign, name) = if muted {
                (Sign::SoundOff, "Turn the sound on")
            } else {
                (Sign::Sound, "Turn the sound off")
            };
            Button::icon("page-sound", sign, name)
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, move |this, _, cx| {
                    this.ask_page(PageAsk::Mute(!muted), cx);
                }))
        });
        let percent = self.page_zoom();
        let zoomed = (percent != self.usual_zoom()).then(|| {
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
        let site = self.site_button(id, &url, cx);
        Some(
            gpui::div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s2())
                .children(open)
                .children(zoomed)
                .children(sound)
                .child(site)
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
            && self
                .open_page_id()
                .is_some_and(|id| self.store.link.sign_in_site(id).is_some());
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
            self.beside_item(cx).keys(self.shortcut("split.choose")),
        ];
        if self.front.video_epoch == Some(self.front.tools.epoch) {
            read.push(
                item("page-pip", "Picture in picture", Sign::Pip, "")
                    .on_press(ask(|| PageAsk::PictureInPicture)),
            );
        }
        read.extend(self.site_actions(cx));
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
            item("page-save", "Save page…", Sign::Download, "page.save")
                .on_press(ask(|| PageAsk::Save)),
            item("page-print", "Print…", Sign::Print, "page.print")
                .on_press(ask(|| PageAsk::Print)),
        ];
        if self.compact_head() {
            use super::{flow::FlowIntent, Command};
            let info = self.open_page_id().and_then(|id| self.page_state(id));
            let command = |id: &'static str, name: &'static str, sign, action| {
                MenuItem::new(id, name)
                    .sign(sign)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.command(action, w, cx)))
            };
            keep.extend([
                command("page-back", "Back", Sign::Back, Command::Back)
                    .disabled(self.open_page_id().is_none_or(|id| {
                        !self.can_travel(id, false, info.is_some_and(|p| p.back))
                    })),
                command("page-forward", "Forward", Sign::Forward, Command::Forward).disabled(
                    self.open_page_id().is_none_or(|id| {
                        !self.can_travel(id, true, info.is_some_and(|p| p.forward))
                    }),
                ),
                if info.is_some_and(|p| p.loading) {
                    command(
                        "page-stop",
                        "Stop loading",
                        Sign::Close,
                        Command::StopLoading,
                    )
                } else {
                    command("page-reload", "Reload", Sign::Reload, Command::Reload)
                },
                command(
                    "page-sidebar",
                    "Toggle sidebar",
                    Sign::Sidebar,
                    Command::Sidebar,
                ),
            ]);
            if !self.store.link.private {
                read.extend([
                    MenuItem::new("page-record", "Record a workflow")
                        .sign(Sign::Video)
                        .disabled(self.flow.recorder.is_some())
                        .on_press(
                            self.on_shell(cx, |s, _, cx| s.flow_intent(FlowIntent::Record, cx)),
                        ),
                    MenuItem::new("page-grab", "Capture part of the page")
                        .sign(Sign::Camera)
                        .on_press(
                            self.on_shell(cx, |s, _, cx| s.flow_intent(FlowIntent::Grab, cx)),
                        ),
                ]);
            }
        }
        let under = vec![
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
            .on_press(self.on_shell(cx, |s, _, _| {
                if let Some(id) = s.open_page_id() {
                    s.pages.borrow_mut().hard_reload(id)
                }
            })),
            item("page-source", "View source", Sign::Code, "page.viewSource")
                .on_press(self.on_shell(cx, |this, _, cx| this.read_source(cx))),
        ];
        let menu = Menu::new("page-menu", size::find())
            .titled("Page", keep)
            .titled("Tools", read)
            .titled("Developer", under);
        let owner = cx.weak_entity();
        let was = self.front.menu_open;
        let more = Opens::new(
            "page-more-opens",
            move |open, key| {
                let button = Button::icon("page-more", Sign::More, "Page actions")
                    .on(open)
                    .on_press(move |window, cx| key(window, cx));
                gpui::div().child(button).children((was != open).then(|| {
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, w, cx| {
                            w.defer(cx, move |_, cx| {
                                let _ = owner.update(cx, |s, cx| s.page_menu_changed(open, cx));
                            })
                        },
                    )
                    .absolute()
                    .size_0()
                }))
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
