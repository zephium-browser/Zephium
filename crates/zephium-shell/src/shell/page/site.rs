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
    /// To be loaded again once the changed rules are in place.
    waits: Option<CardId>,
}

fn origin(url: &str) -> Option<PageOrigin> {
    PageOrigin::from_url(&url::Url::parse(url).ok()?).ok()
}

fn site_paused(view: Option<&zephium_host::contract::Frame>, url: &str) -> bool {
    let site = zephium_core::blocker::BlockerSite::from_url(url);
    view.zip(site)
        .is_some_and(|(view, site)| view.sites.value.exceptions.contains(&site))
}

fn head_high() -> Pixels {
    size::table_row() + space::s4()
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

    fn site_panel(&self, url: &str, cx: &mut Context<Self>) -> (AnyElement, Pixels) {
        if let Some(own) = zephium_core::navigation::extension_page(url) {
            return self.own_panel(url, &own, cx);
        }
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

        // Questions about cookies. What lets a site's ads through lets
        // everything of the site through.
        let everywhere = self
            .everyday
            .view
            .as_ref()
            .is_none_or(|v| !v.sites.value.cookies_ask);
        let paused = site_paused(self.everyday.view.as_deref(), url);
        let refuses = everywhere && !paused && !known.as_ref().is_some_and(|k| k.cookies_ask_here);
        let words: SharedString = match () {
            _ if !everywhere => "Off everywhere".into(),
            _ if paused => "Allowed here".into(),
            _ => "".into(),
        };
        let cookies = "Say no to cookie banners";
        let shell = cx.weak_entity();
        let turns = at.clone();
        let switch = Switch::new("site-cookies", cookies, refuses)
            .disabled(!everywhere || paused || private || known.is_none())
            .on_change(move |refuse, _, cx| {
                let Some(origin) = turns.clone() else { return };
                let _ = shell.update(cx, |this, cx| this.say_no_on_site(origin, refuse, cx));
            });
        rows.push(
            line()
                .child(name(cookies))
                .child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(words),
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
        let head = self.site_head(url, host.into(), about.into(), about_ink, cx);
        let head_high = head_high();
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

    fn site_head(
        &self,
        url: &str,
        name: SharedString,
        about: SharedString,
        ink: gpui::Hsla,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(head_high())
            .px(space::s4())
            .child(self.site_lead(url, &name).draw(look.ink.secondary, &look))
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
                            .child(name),
                    )
                    .child(
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(ink)
                            .child(about),
                    ),
            )
    }

    /// An extension's own page is no site: only whose it is counts here.
    fn own_panel(&self, url: &str, own: &str, cx: &mut Context<Self>) -> (AnyElement, Pixels) {
        let name = self.board.borrow().site_words(own);
        let about = "A page of this extension, not a website";
        let ink = cx.look().ink.tertiary;
        let head = self.site_head(url, name, about.into(), ink, cx);
        let id = own.to_owned();
        let manage = Button::new("own-manage", "Manage extension")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |this, _, cx| {
                let added = this.added();
                let own = added.installed.iter().find(|e| e.id == id);
                this.show_extension(own.map(|e| e.install), cx)
            }));
        let pad = space::s8();
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::control_l())
            .px(space::s4())
            .child(manage);
        let panel = div()
            .flex()
            .flex_col()
            .size_full()
            .p(pad)
            .child(head)
            .child(line);
        let high = pad * 2. + head_high() + size::control_l();
        (panel.into_any_element(), high)
    }

    pub(in crate::shell) fn say_no_on_site(
        &mut self,
        origin: PageOrigin,
        refuse: bool,
        cx: &mut Context<Self>,
    ) {
        self.front.site.waits = self.open_page_id();
        self.browse_then(
            Ask::Site(SiteAsk::CookiesOn { origin, refuse }),
            |this, done, cx| {
                if let Err(words) = done {
                    this.front.site.waits = None;
                    this.notice(words, cx);
                }
            },
            cx,
        );
    }

    /// The page whose cookie switch was turned, now that the rules say so too.
    pub fn site_rules_settled(
        &mut self,
        profile: zephium_core::ids::ProfileId,
        cx: &mut Context<Self>,
    ) {
        if profile == self.store.scope().0.profile
            && let Some(id) = self.front.site.waits.take()
        {
            self.pages.borrow_mut().reload(id);
            cx.notify();
        }
    }

    pub(in crate::shell) fn reload_front(&mut self, cx: &mut Context<Self>) {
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
        let site = crate::media::site(origin.as_str());
        self.browse_then(
            Ask::Site(SiteAsk::ClearData(origin)),
            move |this, done, cx| match done {
                Ok(()) => {
                    if let Some(site) = site {
                        this.forget_site_pictures(site, cx);
                    }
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
