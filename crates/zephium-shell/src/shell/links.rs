use super::Shell;
use crate::model::{Ask, CardId};
use gpui::{Anchor, Context, Window};
use zephium_core::ids::ProfileId;
use zephium_host::{
    launch::{Request, Target},
    profiles::{LinkSource, ProfileAsk, ProfilesView},
};
use zephium_ui::{
    parts::{Body, Button, ButtonSize, Menu, MenuItem, Notice, Opens},
    sign::Sign,
    tokens::size,
};

struct Links(async_channel::Sender<Request>);
impl gpui::Global for Links {}

pub(super) struct Offer {
    pub(super) card: CardId,
    url: url::Url,
    sender: Option<LinkSource>,
    moved: bool,
    profiles: std::sync::Arc<ProfilesView>,
}

impl Shell {
    pub fn install_links(send: async_channel::Sender<Request>, cx: &mut gpui::App) {
        cx.set_global(Links(send))
    }
    pub fn accepts_links(&self) -> bool {
        !self.store.link.sealed() && !self.store.link.private
    }

    #[cfg(test)]
    pub fn external(&mut self, target: Target, cx: &mut Context<Self>) {
        self.open_link(
            target,
            None,
            None,
            self.store.state.profiles.value.clone(),
            cx,
        )
    }
    pub fn open_link(
        &mut self,
        target: Target,
        sender: Option<LinkSource>,
        opened: Option<tokio::sync::oneshot::Sender<bool>>,
        profiles: std::sync::Arc<ProfilesView>,
        _cx: &mut Context<Self>,
    ) {
        if !self.accepts_links() {
            return;
        }
        let url = match &target {
            Target::Page(url) => Some(url.clone()),
            _ => None,
        };
        let moved = opened.is_some();
        self.then(Ask::External(target), move |s, done, w, cx| {
            let card = done.and_then(|d| d.card);
            if let Some(reply) = opened {
                let _ = reply.send(card.is_some());
            }
            let Some(card) = card else {
                return s.notice("Couldn’t open this item. Try again.", cx);
            };
            s.touch(card);
            s.open_card(card, w, cx);
            let mine = s.store.scope().0.profile;
            if profiles.profiles.len() > 1
                && let Some(url) = url
                && let Some(profile) = profiles.profiles.iter().find(|p| p.id == mine)
            {
                let name = &profile.name;
                let line = if moved {
                    format!("Always open in {name}:")
                } else {
                    format!("Opened in {name}")
                };
                s.say_once(line.into(), Sign::Page, cx);
                s.notices.link = Some(Offer {
                    card,
                    url,
                    sender,
                    moved,
                    profiles,
                });
            }
        });
    }

    pub(super) fn link_actions(
        &self,
        mut line: Notice,
        offer: &Offer,
        cx: &Context<Self>,
    ) -> Notice {
        let card = offer.card;
        if offer.moved {
            for (i, source) in LinkSource::site(&offer.url)
                .into_iter()
                .chain(offer.sender.clone())
                .enumerate()
            {
                let (label, help) = match &source {
                    LinkSource::Site(site) => (
                        "This site".to_owned(),
                        format!("Always open links to {site} here"),
                    ),
                    LinkSource::App { name, .. } => (
                        format!("Links from {name}"),
                        format!("Always open links from {name} here"),
                    ),
                };
                line = line.action(
                    Button::new(("remember-link", i), label)
                        .help(help)
                        .help_above()
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |s, _, cx| {
                            if !s
                                .notices
                                .link
                                .as_ref()
                                .is_some_and(|o| o.card == card && o.moved)
                            {
                                return;
                            }
                            s.quiet(cx);
                            s.then(
                                Ask::Profiles(ProfileAsk::RememberLink(source.clone())),
                                |s, done, _, cx| {
                                    if done.is_some() {
                                        s.confirmed("Saved in Settings under Profiles", cx)
                                    } else {
                                        s.notice("Couldn’t save this link rule.", cx)
                                    }
                                },
                            );
                        })),
                );
            }
            return line;
        }
        let view = &offer.profiles;
        let others = view
            .profiles
            .iter()
            .filter(|p| p.id != self.store.scope().0.profile)
            .collect::<Vec<_>>();
        let action = |id| self.on_shell(cx, move |s, w, cx| s.move_link(card, id, w, cx));
        if let [other] = others.as_slice()
            && other.name.chars().count() <= 18
        {
            return line.action(
                Button::new("move-link", format!("Open in {}", other.name))
                    .size(ButtonSize::Small)
                    .on_press(action(other.id)),
            );
        }
        let items = others
            .into_iter()
            .enumerate()
            .map(|(i, p)| MenuItem::new(("move-link", i), p.name.clone()).on_press(action(p.id)))
            .collect();
        line.action(
            Opens::new(
                "link-profiles",
                |on, key| {
                    Button::new("move-link-menu", "Open in…")
                        .size(ButtonSize::Small)
                        .on(on)
                        .on_press(move |w, c| key(w, c))
                },
                Body::Menu(Menu::new("link-destinations", size::menu_choices()).group(items)),
            )
            .anchor(Anchor::BottomRight),
        )
    }

    fn move_link(
        &mut self,
        card: CardId,
        profile: ProfileId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self
            .notices
            .link
            .as_ref()
            .filter(|o| !o.moved && o.card == card && self.front_card() == Some(card))
        else {
            return;
        };
        if self.notices.moving.is_some() {
            return;
        }
        let (opened, reply) = tokio::sync::oneshot::channel();
        let request = Request::MoveLink {
            profile,
            url: Box::new(offer.url.clone()),
            sender: offer.sender.clone(),
            opened,
        };
        if !cx
            .try_global::<Links>()
            .is_some_and(|v| v.0.try_send(request).is_ok())
        {
            return self.notice("Couldn’t move the page. Try again.", cx);
        }
        self.quiet(cx);
        self.notices.moving = Some(cx.spawn_in(w, async move |this, cx| {
            let ok = reply.await == Ok(true);
            let _ = this.update_in(cx, |s, w, cx| {
                s.notices.moving = None;
                if !ok {
                    return s.notice("Couldn’t move the page. Try again.", cx);
                }
                if s.cards().iter().any(|c| c.id == card) {
                    s.remove(vec![card], w, cx)
                }
            });
        }));
    }
}
