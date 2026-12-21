//! What belongs to the open page's site, in one place: whether it is private,
//! ads and trackers, how large it is read, what it may do, and what it keeps.

use gpui::{
    div, Anchor, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled,
};
use zephium_core::permissions::{PageOrigin, RememberedPagePermission};
use zephium_host::contract::Ask;
use zephium_host::sites::SiteAsk;
use zephium_ui::parts::{Body, Button, ButtonKind, ButtonSize, Chip, Opens, Switch, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use crate::model::CardId;
use crate::shell::Shell;

/// More decisions than this are looked through in settings.
const GIVEN: usize = 4;

#[derive(Default)]
pub(super) struct Site {
    /// The site its owner was last asked about, while this place is open.
    asked: Option<PageOrigin>,
    /// Asking whether its cookies should go.
    sure: bool,
}

fn origin(url: &str) -> Option<PageOrigin> {
    PageOrigin::from_url(&url::Url::parse(url).ok()?).ok()
}

/// Nobody between here and the site can read the page. One of this computer
/// never leaves it.
pub(super) fn unread_by_others(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return true;
    };
    url.scheme() != "http"
        || match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
            None => true,
        }
}

impl Shell {
    pub(super) fn site_button(&self, id: CardId, url: &str, cx: &mut Context<Self>) -> AnyElement {
        if self.hiding.is_some() {
            return Button::icon("stop-hiding", Sign::Close, "Stop hiding")
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, |this, _, cx| this.end_hiding(false, cx)))
                .into_any_element();
        }
        let (panel, high) = self.site_panel(url, cx);
        let at = origin(url);
        let shell = cx.weak_entity();
        Opens::new(
            ("site-opens", crate::shell::canvas_id(id) as u64),
            move |open, key| {
                // Its owner is asked once each time this place opens.
                let asks = gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        let at = at.filter(|_| open);
                        window.defer(cx, move |_, cx| {
                            let _ = shell.update(cx, |this, cx| this.look_at_site(at, cx));
                        });
                    },
                );
                let button = Button::icon("site", Sign::Tune, "This site")
                    .size(ButtonSize::Small)
                    .on(open)
                    .on_press(move |window, cx| key(window, cx));
                div()
                    .relative()
                    .child(button)
                    .child(asks.absolute().size_0())
            },
            Body::Panel(gpui::size(size::site(), high), panel),
        )
        .anchor(Anchor::TopRight)
        .into_any_element()
    }

    /// Asks the sites' owner about the open site, or forgets it was asked.
    pub(super) fn look_at_site(&mut self, at: Option<PageOrigin>, cx: &mut Context<Self>) {
        if self.front.site.asked == at {
            return;
        }
        self.front.site.asked = at.clone();
        self.front.site.sure = false;
        if let Some(at) = at.filter(|_| !self.store.link.private) {
            // A page still asleep has nothing to tell yet. That is no news.
            self.browse_then(Ask::Site(SiteAsk::Inspect(at)), |_, _, _| (), cx);
        }
        cx.notify();
    }

    pub(super) fn page_menu_changed(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.front.menu_open == open {
            return;
        }
        self.front.menu_open = open;
        self.front.video = None;
        self.front.video_epoch = None;
        if open && let Some(id) = self.open_page_id() {
            let at = self.page_address(id).as_deref().and_then(origin);
            if let Some(at) = at.filter(|_| !self.store.link.private) {
                self.browse_then(Ask::Site(SiteAsk::Inspect(at)), |_, _, _| (), cx);
            }
            let epoch = self.front.tools.epoch;
            if let Some(result) = self.pages.borrow().check_chrome(id, epoch, false) {
                self.front.video = Some(cx.spawn(async move |this, cx| {
                    if result.await == Ok(true) {
                        let _ = this.update(cx, |s, cx| {
                            if s.open_page_id() == Some(id)
                                && s.front.tools.epoch == epoch
                                && s.front.menu_open
                            {
                                s.front.video_epoch = Some(epoch);
                                cx.notify();
                            }
                        });
                    }
                }));
            }
        }
        cx.notify();
    }

    pub(super) fn site_actions(&self, cx: &Context<Self>) -> Vec<zephium_ui::parts::MenuItem> {
        use zephium_ui::parts::MenuItem;
        let Some(at) = self
            .open_page_id()
            .and_then(|id| self.page_address(id))
            .as_deref()
            .and_then(origin)
        else {
            return vec![];
        };
        let known = self
            .everyday
            .view
            .as_ref()
            .map(|view| &view.sites.value)
            .filter(|v| v.origin.as_ref() == Some(&at) && !self.store.link.private);
        let on = known.is_some_and(|s| s.enabled && s.blocking.unwrap_or(true));
        let from = at.clone();
        let mut block = MenuItem::new("page-block", "Block ads and trackers")
            .sign(Sign::Shield)
            .disabled(known.is_none_or(|s| !s.enabled))
            .on_press(self.on_shell(cx, move |s, _, cx| {
                if s.open_page_id()
                    .and_then(|id| s.page_address(id))
                    .as_deref()
                    .and_then(origin)
                    .as_ref()
                    != Some(&from)
                {
                    return;
                }
                let ask = Ask::Site(SiteAsk::Block {
                    origin: from.clone(),
                    enabled: !on,
                });
                s.browse_then(
                    ask,
                    |s, done, cx| match done {
                        Ok(()) => s.reload_front(cx),
                        Err(words) => s.notice(words, cx),
                    },
                    cx,
                );
            }));
        if on {
            block = block.ticked();
        }
        vec![
            block,
            MenuItem::new("page-hide", "Hide part of this page")
                .sign(Sign::Crop)
                .disabled(known.is_none())
                .on_press(self.on_shell(cx, move |s, _, cx| s.start_hiding(at.clone(), cx))),
        ]
    }

    fn site_panel(&self, url: &str, cx: &mut Context<Self>) -> (AnyElement, Pixels) {
        let look = cx.look();
        let host = crate::media::site(url).unwrap_or_else(|| url.to_owned());
        let at = origin(url);
        let safe = unread_by_others(url);
        let private = self.store.link.private;
        let view = self.everyday.view.as_ref().map(|v| v.sites.value.clone());
        let known = view.filter(|v| v.origin.is_some() && v.origin == at);
        let line = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s8())
                .h(size::control_l())
                .px(space::s4())
        };
        let name = |words: &'static str| {
            div()
                .flex_1()
                .min_w_0()
                .one_line()
                .step(text::body())
                .text_color(look.ink.primary)
                .child(words)
        };
        let mut rows: Vec<AnyElement> = Vec::new();

        // Ads and trackers.
        let all = self
            .everyday
            .view
            .as_ref()
            .is_none_or(|v| v.sites.value.enabled);
        let on = all && known.as_ref().and_then(|k| k.blocking).unwrap_or(true);
        let count: SharedString = match known.as_ref().and_then(|k| k.blocked) {
            _ if !all => "Off everywhere".into(),
            _ if !on => "Allowed here".into(),
            Some(0) | None => "".into(),
            Some(n) => format!("{n} blocked").into(),
        };
        let ads = "Block ads and trackers";
        let shell = cx.weak_entity();
        let turns = at.clone();
        let switch = Switch::new("site-ads", ads, on)
            .disabled(!all || private || known.is_none())
            .on_change(move |enabled, _, cx| {
                let Some(origin) = turns.clone() else { return };
                let ask = Ask::Site(SiteAsk::Block { origin, enabled });
                let _ = shell.update(cx, |this, cx| {
                    this.browse_then(
                        ask,
                        |this, done, cx| match done {
                            // The page on screen was loaded the other way.
                            Ok(()) => this.reload_front(cx),
                            Err(words) => this.notice(words, cx),
                        },
                        cx,
                    );
                });
            });
        rows.push(
            line()
                .child(name(ads))
                .child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(count),
                )
                .child(switch)
                .into_any_element(),
        );

        // How large it is read.
        let percent = self.page_zoom();
        let step = |id: &'static str, sign: Sign, name: &'static str, larger: bool| {
            Button::icon(id, sign, name)
                .size(ButtonSize::Small)
                .disabled(zephium_core::zoom::step(percent, larger) == percent)
                .on_press(self.on_shell(cx, move |this, _, cx| this.zoom_page(Some(larger), cx)))
        };
        rows.push(
            line()
                .child(name("Size"))
                .child(step("site-smaller", Sign::Minus, "Smaller", false))
                .child(
                    Button::new("site-size", format!("{percent}%"))
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .disabled(percent == self.usual_zoom())
                        .on_press(self.on_shell(cx, |this, _, cx| this.zoom_page(None, cx))),
                )
                .child(step("site-larger", Sign::Add, "Larger", true))
                .into_any_element(),
        );

        // What was decided for it, each to be taken back.
        let given = known.as_ref().map(|k| k.permissions.clone());
        let given = given.unwrap_or_default();
        let given: Vec<_> = given.iter().take(GIVEN).enumerate().collect();
        for (said, decision) in [
            ("Allowed", RememberedPagePermission::Allow),
            ("Not allowed", RememberedPagePermission::Deny),
        ] {
            let these: Vec<_> = given.iter().filter(|g| g.1.decision == decision).collect();
            for (row, pair) in these.chunks(2).enumerate() {
                let chips =
                    pair.iter().map(|(n, one)| {
                        let back = (*one).clone();
                        Chip::new(("site-given", *n), crate::shell::places::about(one))
                            .removable()
                            .on_press(self.on_shell(cx, move |this, _, cx| {
                                this.take_back_here(back.clone(), cx)
                            }))
                    });
                rows.push(
                    line()
                        .child(name(if row == 0 { said } else { "" }))
                        .children(chips)
                        .into_any_element(),
                );
            }
        }

        // What it keeps here.
        if !private {
            let sure = self.front.site.sure;
            let end = if sure {
                let clears = at.clone();
                div()
                    .flex()
                    .flex_none()
                    .gap(space::s6())
                    .child(
                        Button::new("site-keep", "Keep")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, |this, _, cx| {
                                this.front.site.sure = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("site-clear", "Clear")
                            .kind(ButtonKind::Danger)
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |this, _, cx| {
                                if let Some(origin) = clears.clone() {
                                    this.clear_site(origin, cx)
                                }
                            })),
                    )
            } else {
                div().flex_none().child(
                    Button::new("site-ask-clear", "Clear…")
                        .size(ButtonSize::Small)
                        .disabled(known.is_none())
                        .on_press(self.on_shell(cx, |this, _, cx| {
                            this.front.site.sure = true;
                            cx.notify();
                        })),
                )
            };
            let words = if sure {
                "You will be signed out here"
            } else {
                "Cookies and data"
            };
            rows.push(line().child(name(words)).child(end).into_any_element());
        }

        if let (Some(known), Some(origin)) = (&known, at.clone()) {
            let from = origin.clone();
            rows.push(
                line()
                    .child(
                        Button::new("pick-hidden", "Hide part of this page")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |this, _, cx| {
                                this.start_hiding(from.clone(), cx)
                            })),
                    )
                    .into_any_element(),
            );
            for (i, h) in known.hidden.iter().enumerate() {
                let from = origin.clone();
                let rule = h.id;
                rows.push(
                    line()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .step(text::small())
                                .child(h.label.clone()),
                        )
                        .child(
                            Button::new(("show-hidden", i), "Show again")
                                .size(ButtonSize::Small)
                                .on_press(self.on_shell(cx, move |this, _, cx| {
                                    this.browse(
                                        Ask::Site(SiteAsk::Restore {
                                            origin: from.clone(),
                                            rule,
                                        }),
                                        cx,
                                    )
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        let (about_ink, about) = if safe {
            (look.ink.tertiary, "The connection is private")
        } else {
            let words = "Others on the network can read this page";
            (look.status.wait.text, words)
        };
        let head_high = size::table_row() + space::s4();
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(head_high)
            .px(space::s4())
            .child(self.site_lead(url, &host).draw(look.ink.secondary, &look))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(host),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(about_ink)
                            .child(about),
                    ),
            );
        let pad = space::s8();
        let high = pad * 2. + head_high + size::control_l() * rows.len() as f32;
        let high = high.min(size::control_l() * 10.);
        let panel = div()
            .id("site-rows")
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .size_full()
            .p(pad)
            .child(head)
            .children(rows)
            .into_any_element();
        (panel, high)
    }

    fn reload_front(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.open_page_id() {
            self.pages.borrow_mut().reload(id);
        }
        cx.notify();
    }

    fn take_back_here(
        &mut self,
        given: zephium_core::permissions::SitePermission,
        cx: &mut Context<Self>,
    ) {
        use zephium_core::permissions::SitePermissionKind as Kind;
        let origin = given.origin;
        let ask = match (given.kind, given.scheme) {
            (Kind::AppLinks, Some(scheme)) => SiteAsk::ForgetAppLink { origin, scheme },
            (kind, _) => SiteAsk::Permission {
                origin,
                kind,
                decision: None,
            },
        };
        self.browse(Ask::Site(ask), cx);
    }

    fn clear_site(&mut self, origin: PageOrigin, cx: &mut Context<Self>) {
        self.front.site.sure = false;
        self.browse_then(
            Ask::Site(SiteAsk::ClearData(origin)),
            |this, done, cx| match done {
                Ok(()) => {
                    let view = this.everyday.view.as_ref();
                    let partly = view.is_some_and(|v| v.sites.value.partially_cleared);
                    this.say(
                        Sign::Delete,
                        if partly {
                            "Cleared most of it. Some data may be left until you restart."
                        } else {
                            "Cookies and data cleared"
                        },
                        None,
                        cx,
                    );
                    this.reload_front(cx);
                }
                Err(words) => this.notice(words, cx),
            },
            cx,
        );
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// What the sites' owner would say of the open page, to look at.
    pub fn pretend_site(
        &mut self,
        change: impl FnOnce(&mut zephium_host::sites::SiteState),
        cx: &mut Context<Self>,
    ) {
        use zephium_host::{owner::State, sites::SiteState};
        let Some(view) = &mut self.everyday.view else {
            return;
        };
        let mut site = SiteState {
            enabled: true,
            ..Default::default()
        };
        change(&mut site);
        std::sync::Arc::make_mut(view).sites = std::sync::Arc::new(State {
            revision: 0,
            value: std::sync::Arc::new(site),
            error: None,
        });
        cx.notify();
    }
}
