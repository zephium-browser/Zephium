//! Pages that could not be shown, drawn by us in their place. Each says what
//! happened in plain words and offers the one thing that helps.

use gpui::{
    div, AnyElement, Bounds, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, Styled,
};
use zephium_core::ports::engine::{NavigationBlockReason as Block, NavigationFailureReason as Why};
use zephium_ui::parts::{Button, ButtonKind, Halt, Tone};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, ActiveLook as _};

use super::act;
use crate::model::CardId;
use crate::shell::ask::{Answer, Asking, Question};
use crate::shell::{Command, Shell};
use zephium_host::contract::PageState;

/// A stopped page the person went back from, while the page before it is
/// still there.
#[derive(Default)]
pub(in crate::shell) struct Known {
    left: Option<(CardId, Option<String>)>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    proxy_notice: std::rc::Rc<std::cell::Cell<Option<CardId>>>,
}

/// The one thing to do about it.
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Again,
    Address,
    Back,
}

struct Told {
    sign: Sign,
    tone: Tone,
    name: String,
    about: String,
    first: Do,
    then: Option<Do>,
}

/// Asked over plain http, so a network's sign-in page can take its place. The
/// name is reserved for examples and leads nowhere else.
const SIGN_IN_PROBE: &str = "http://example.com/";

/// What else the person can look at when the site may not be at fault.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Network {
    Proxy,
    SignIn,
}

fn network(why: Option<Why>, behind_proxy: bool) -> Option<Network> {
    match why {
        None
        | Some(Why::Offline | Why::HostNotFound | Why::Unreachable | Why::TimedOut | Why::Other)
            if behind_proxy =>
        {
            Some(Network::Proxy)
        }
        // How a hotel's or a train's network looks before its sign-in.
        Some(Why::Certificate(_) | Why::Insecure | Why::TimedOut) => Some(Network::SignIn),
        _ => None,
    }
}

fn told(why: Option<Why>, host: &str) -> Told {
    let host = if host.is_empty() { "This site" } else { host };
    let plain = |sign, name: String, about: &str, first, then| Told {
        sign,
        tone: Tone::Plain,
        name,
        about: about.into(),
        first,
        then: Some(then),
    };
    match why {
        Some(Why::Offline) => plain(
            Sign::Offline,
            "You are offline".into(),
            "Look at your Wi-Fi or cable, then try again.",
            Do::Again,
            Do::Back,
        ),
        Some(Why::HostNotFound) => plain(
            Sign::Search,
            format!("There is no site at {host}"),
            "One wrong letter in the address is enough. If it is right, the site may be gone.",
            Do::Address,
            Do::Again,
        ),
        Some(Why::Unreachable) => plain(
            Sign::Page,
            format!("{host} doesn’t answer"),
            "The site may be down for a while. Other sites should work as usual.",
            Do::Again,
            Do::Back,
        ),
        Some(Why::TimedOut) => plain(
            Sign::Clock,
            format!("{host} takes too long"),
            "The site is there but very slow, or your connection is. Try again in a moment.",
            Do::Again,
            Do::Back,
        ),
        Some(Why::Insecure) => Told {
            sign: Sign::Lock,
            tone: Tone::Wait,
            name: format!("{host} has no private connection"),
            about: "Others on the way could read and change what you send, so Zephium didn’t \
                    open it."
                .into(),
            first: Do::Back,
            then: Some(Do::Again),
        },
        Some(Why::Certificate(_)) => Told {
            sign: Sign::Lock,
            tone: Tone::Bad,
            name: format!("{host} can’t prove who it is"),
            about: "Someone could be standing between you and the site, so Zephium didn’t open \
                    it."
            .into(),
            first: Do::Back,
            then: Some(Do::Again),
        },
        Some(Why::Blocked(Block::Badware)) => Told {
            sign: Sign::Shield,
            tone: Tone::Bad,
            name: "Zephium stopped this page".into(),
            about: "It's on a list of dangerous sites known for scams or harmful software, so nothing was loaded.".into(),
            first: Do::Back,
            then: None,
        },
        Some(Why::Blocked(Block::FilterLists)) => Told {
            sign: Sign::Shield,
            tone: Tone::Plain,
            name: "Zephium stopped this page".into(),
            about: "It's on a list of addresses used for ads and tracking, so nothing was loaded.".into(),
            first: Do::Back,
            then: None,
        },
        Some(Why::SignIn) => plain(
            Sign::Lock,
            format!("{host} wants a name and a password"),
            "The page opens once you sign in. Try again to see the question once more.",
            Do::Again,
            Do::Back,
        ),
        Some(Why::Other) | None => plain(
            Sign::Wrong,
            "This page couldn’t be opened".into(),
            "Try it again. If it keeps failing, the trouble is most likely on the site’s side.",
            Do::Again,
            Do::Back,
        ),
    }
}

/// The page asks whether to go on past a certificate that doesn't hold.
fn certificate(a: &Asking, cx: &Context<Shell>) -> Option<Halt> {
    let Question::Certificate {
        problem,
        can_continue,
    } = &a.question
    else {
        return None;
    };
    let (card, ticket) = (a.card, a.id);
    let button = |id: &'static str, name: &'static str, kind: ButtonKind, answer: Answer| {
        // Two pages may stand side by side: each answers its own question.
        let button = Button::new(id, name)
            .kind(kind)
            .on_press(act(cx, move |this, _, cx| {
                this.answer_at(card, ticket, answer.clone(), cx)
            }));
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let button =
            crate::shell::check::locate(button, a.buttons[usize::from(id == "halt-then")].clone());
        button
    };
    let halt = Halt::new(
        "halt",
        Sign::Lock,
        format!("{} can’t prove who it is", a.site),
        format!(
            "{} Someone could be reading or changing what you send. Go back, unless you \
             know why this happens.",
            crate::shell::ask::sentence(problem)
        ),
    )
    .tone(Tone::Bad)
    .action(button(
        "halt-first",
        "Go back",
        ButtonKind::Main,
        Answer::Back,
    ));
    Some(if *can_continue {
        halt.aside(button(
            "halt-then",
            "Continue anyway",
            ButtonKind::Bare,
            Answer::Proceed,
        ))
    } else {
        halt
    })
}

impl Shell {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn proxy_notice(&self, id: CardId) -> bool {
        self.everyday.halt.proxy_notice.get() == Some(id)
    }

    /// Whether it went through the proxy and may have failed for that.
    fn through_proxy(&self, page: &PageState) -> bool {
        self.store.state.settings.value.proxy().is_some()
            && matches!(
                page.failure,
                None | Some(
                    Why::Offline
                        | Why::HostNotFound
                        | Why::Unreachable
                        | Why::TimedOut
                        | Why::Other
                )
            )
    }

    /// What is told about a page that did not come.
    fn tells(&self, page: &PageState, own: bool, host: &str) -> Told {
        if own {
            Told {
                sign: Sign::Wrong,
                tone: Tone::Plain,
                name: "This page couldn’t be opened".into(),
                about: format!("It belongs to {host}, an extension. Try it again."),
                first: Do::Again,
                then: Some(Do::Back),
            }
        } else if self.through_proxy(page) {
            Told {
                sign: Sign::Offline,
                tone: Tone::Plain,
                name: "Couldn’t open this page through the proxy".into(),
                about: "Check the proxy address and your connection, then try again.".into(),
                first: Do::Again,
                then: Some(Do::Back),
            }
        } else {
            told(page.failure, host)
        }
    }

    /// The same in one line, for where the page stands on the canvas.
    pub(crate) fn halted(&self, id: CardId, page: &PageState) -> Option<SharedString> {
        if !page.failed || page.loading {
            return None;
        }
        let known = Some(page.url.as_str()).filter(|url| !url.is_empty());
        let address = page.refused.as_deref().or(known);
        let address = address.or_else(|| self.store.address(id))?;
        let own = zephium_core::navigation::extension_page(address).is_some();
        let host = crate::media::site(address).unwrap_or_default();
        let host = match own {
            true => self.board.borrow().site_words(&host).to_string(),
            false => host,
        };
        Some(self.tells(page, own, &host).name.into())
    }

    /// Over the place of a page that has nothing to show, and the room it
    /// takes from the page.
    pub(in crate::shell) fn render_stopped(
        &mut self,
        id: CardId,
        room: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        if self.places.open.is_some() || self.top.value() < 0.99 {
            return None;
        }
        let page = self.store.state.pages.cards.get(&id).cloned();
        let page = page.unwrap_or_default();
        let crashed = self.board.borrow().crashed.contains(&id);
        let asked = self.asking.iter().find(|a| a.card == id);
        let certificate = asked.and_then(|a| certificate(a, cx));
        let address = page.refused.clone().unwrap_or_else(|| {
            if page.url.is_empty() {
                self.store.address(id).unwrap_or_default().to_owned()
            } else {
                page.url.clone()
            }
        });
        let own = zephium_core::navigation::extension_page(&address).is_some();
        let host = crate::media::site(&address).unwrap_or_default();
        let host = if own {
            self.board.borrow().site_words(&host).to_string()
        } else {
            host
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let mut probe = None;
        let halt = if let Some(halt) = certificate {
            halt
        } else if self.local_pdf(id) && page.failed {
            self.document_halt(
                id,
                page.document_error
                    .unwrap_or(zephium_host::documents::Problem::Invalid),
                cx,
            )
        } else if let Some(halt) = self.own_page_waits(id, &address, cx) {
            halt
        } else if let Some(site) = self.paused_site(&address) {
            let mut halt = Halt::new(
                "halt",
                Sign::Clock,
                format!("{site} is paused"),
                format!(
                    "You can open it when focus ends. {} min left.",
                    self.focus_minutes_left()
                ),
            );
            for (key, name, end) in [
                ("five", "Five minutes", false),
                ("end-focus", "End focus", true),
            ] {
                let target = address.clone();
                let site = site.clone();
                let retry = page.failed;
                let button = Button::new(key, name).on_press(act(cx, move |s, _, cx| {
                    s.resume_site(site.clone(), end, cx);
                    if retry {
                        s.pages.borrow_mut().navigate(id, &target);
                    }
                }));
                halt = if end {
                    halt.aside(button.kind(ButtonKind::Bare))
                } else {
                    halt.action(button)
                };
            }
            halt
        } else if crashed {
            Halt::new(
                "halt",
                Sign::Wrong,
                "This page stopped working",
                "What you wrote on it may be lost. Your other pages are fine.",
            )
            .tone(Tone::Bad)
            .address(host.clone())
            .action(self.halt_button("halt-first", Do::Again, true, id, &address, cx))
        } else {
            let left = self.everyday.halt.left.as_ref();
            if !page.failed
                || page.loading
                || left.is_some_and(|(card, at)| *card == id && *at == page.refused)
            {
                return None;
            }
            let through_proxy = self.through_proxy(&page);
            let told = self.tells(&page, own, &host);
            let may_continue = page.list_stop().is_some()
                && self.pages.borrow().main.as_ref().is_some_and(|m| {
                    let m = m.borrow();
                    m.resident(id).is_some() && !m.core.anonymous(id)
                });
            let mut halt = Halt::new("halt", told.sign, told.name, told.about)
                .tone(told.tone)
                .address(if own { host.clone() } else { address.clone() })
                .action(self.halt_button("halt-first", told.first, true, id, &address, cx));
            if may_continue {
                let stopped = page.clone();
                halt = halt
                    .note(if self.store.link.private {
                        "Continuing allows this site until you close this private window."
                    } else {
                        "Continuing allows this site until you quit Zephium."
                    })
                    .aside(
                        Button::new("continue-blocked", "Continue anyway")
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, move |this, _, cx| {
                                let allowed = this.open_page_id() == Some(id)
                                    && this.pages.borrow().main.as_ref().is_some_and(|m| {
                                        m.borrow_mut().continue_blocked(id, &stopped)
                                    });
                                if !allowed {
                                    this.notice("Couldn’t continue to that site. Try again.", cx)
                                }
                            })),
                    );
            } else if let Some(then) = told.then {
                halt = halt.aside(self.halt_button("halt-then", then, false, id, &address, cx));
            }
            let elsewhere = (!own && !through_proxy)
                .then(|| network(page.failure, zephium_host::network::behind_proxy()))
                .flatten();
            halt = match elsewhere {
                Some(Network::Proxy) => halt.note(
                    "This computer uses a proxy: if other sites fail too, ask whoever runs \
                     your network.",
                ),
                Some(Network::SignIn) => halt
                    .note("On hotel or train Wi-Fi, sign in to the network first.")
                    .aside(
                        Button::new("network-sign-in", "Open sign-in page")
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, move |this, _, _| {
                                this.pages.borrow_mut().navigate(id, SIGN_IN_PROBE);
                            })),
                    ),
                None => halt,
            };
            #[cfg(all(debug_assertions, feature = "check-app"))]
            if through_proxy {
                let painted = self.everyday.halt.proxy_notice.clone();
                probe = Some(
                    gpui::canvas(|_, _, _| (), move |_, _, _, _| painted.set(Some(id)))
                        .absolute()
                        .inset_0(),
                );
            }
            halt
        };
        let el = div()
            .id(("halt-place", crate::shell::canvas_id(id) as u64))
            .absolute()
            .left(room.left())
            .top(room.top())
            .w(room.size.width)
            .h(room.size.height)
            .occlude()
            // Of two pages, this is now the one the person is in.
            .capture_any_mouse_down(cx.listener(move |this, _, window, cx| {
                if this.front_card() != Some(id) {
                    this.enter_side(id, window, cx);
                }
            }))
            .flex()
            .items_center()
            .justify_center()
            .px(space::s24())
            // A little above the middle, where the eye rests.
            .pb(crate::shell::head::bar() * 1.5)
            .bg(cx.look().tone.well)
            .child(halt);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let el = el.children(probe);
        let el = el.into_any_element();
        Some((el, room))
    }

    fn halt_button(
        &self,
        id: &'static str,
        what: Do,
        main: bool,
        card: CardId,
        address: &str,
        cx: &Context<Self>,
    ) -> Button {
        let name = match what {
            Do::Again => "Try again",
            Do::Address => "Change the address",
            Do::Back => "Go back",
        };
        let address = address.to_owned();
        let button = Button::new(id, name).on_press(act(cx, move |this, window, cx| match what {
            Do::Again => {
                let page = this.store.state.pages.cards.get(&card);
                let other = page.is_some_and(|p| p.refused.as_ref().is_some_and(|r| *r != p.url));
                this.everyday.halt.left = None;
                if other {
                    // The page itself stayed where it was; ask for the other.
                    this.pages.borrow_mut().navigate(card, &address);
                    cx.notify();
                } else {
                    this.command(Command::Reload, window, cx);
                }
            }
            Do::Address => this.edit_field(window, cx),
            Do::Back => this.leave_stopped(card, window, cx),
        }));
        if main {
            button.kind(ButtonKind::Main)
        } else {
            button.kind(ButtonKind::Bare)
        }
    }

    /// Back to the page that was there, else to the canvas it was opened from.
    fn leave_stopped(&mut self, card: CardId, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let page = self.store.state.pages.cards.get(&card).cloned();
        let page = page.unwrap_or_default();
        let stayed =
            page.refused.as_ref().is_some_and(|r| *r != page.url) && page.navigation.is_some();
        if stayed {
            self.everyday.halt.left = Some((card, page.refused.clone()));
            self.return_focus(window, cx);
            cx.notify();
        } else if page.back {
            self.command(Command::Back, window, cx);
        } else {
            self.go_back(window, cx);
        }
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Stops a page as its engine would report it, to look at.
    pub fn stop_page(
        &mut self,
        id: CardId,
        why: Option<Why>,
        refused: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let state = std::sync::Arc::make_mut(&mut self.store.state);
        let page = std::sync::Arc::make_mut(&mut state.pages)
            .cards
            .entry(id)
            .or_default();
        let page = std::sync::Arc::make_mut(page);
        page.failed = true;
        page.failure = why;
        page.refused = refused;
        cx.notify();
    }
    pub fn crash_page(&mut self, id: CardId, cx: &mut Context<Self>) {
        self.board.borrow_mut().crashed.insert(id);
        cx.notify();
    }
}
