//! What else can be done with a piece of work: naming it, putting it away
//! and getting it back.

use zephium_host::cards::outside::{Action, Conversation};
use zephium_ui::parts::{Menu, MenuItem};
use zephium_ui::sign::Sign;

use super::live::Key;
use super::*;

/// So many that were put away are offered again.
const EARLIER: usize = 6;

/// One that was put away and can come back.
#[derive(Clone)]
pub(in crate::shell) struct Earlier {
    pub key: Key,
    pub maker: zephium_ui::maker::Maker,
    pub title: SharedString,
}

impl Working {
    /// Keeps the last ones that were put away. One that another went on from
    /// is still there as that one.
    pub(super) fn remember(&mut self, rows: &[(Key, protocol::Provider, Conversation)]) {
        let who = |(key, provider, _): &(Key, _, _)| (key.run, known(provider).1);
        self.who = rows.iter().map(who).collect();
        let mut folders: Vec<_> = rows
            .iter()
            .filter_map(|(key, _, c)| Some((key.run.bytes(), c.folder.clone()?)))
            .collect();
        folders.sort_by_key(|(run, _)| std::cmp::Reverse(*run));
        self.folders = folders.into_iter().map(|(_, folder)| folder).collect();
        let mut seen: Vec<_> = rows
            .iter()
            .filter(|(.., c)| !c.archived)
            .filter_map(|(.., c)| c.native.clone())
            .collect();
        let mut away: Vec<_> = rows.iter().filter(|(.., c)| c.archived).collect();
        self.away = away.iter().map(|(key, ..)| key.card).collect();
        away.sort_by_key(|(key, ..)| std::cmp::Reverse(key.run.bytes()));
        self.earlier.clear();
        for (key, provider, told) in away {
            if let Some(native) = &told.native {
                if seen.contains(native) {
                    continue;
                }
                seen.push(native.clone());
            }
            self.earlier.push(Earlier {
                key: *key,
                maker: known(provider).0,
                title: told.title.clone().into(),
            });
            if self.earlier.len() == EARLIER {
                break;
            }
        }
        self.away.extend(self.left.iter().map(|v| v.key.card));
        self.earlier.extend(self.left.iter().cloned());
        self.earlier
            .sort_by_key(|e| std::cmp::Reverse(e.key.run.bytes()));
        self.earlier.truncate(EARLIER);
    }
}

impl Shell {
    /// What can be done with it from its row or from where it lies.
    pub(in crate::shell) fn session_menu(
        &self,
        card: CardId,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> Option<Menu> {
        let work = self.session_layer.read(cx).work(card)?;
        let enter = if cfg!(windows) { "Enter" } else { "↩" };
        let mut first: Vec<MenuItem> = vec![
            self.item("open", "Open in full", cx, move |s, w, cx| {
                s.open_whole(card, None, w, cx)
            })
            .sign(Sign::Open)
            .keys(enter),
            self.item("show", "Show on canvas", cx, move |s, w, cx| {
                s.reach_session(card, w, cx)
            })
            .sign(Sign::Canvas),
            self.item("rename", "Rename", cx, move |s, w, cx| {
                s.rename_item(card, w, cx)
            })
            .sign(Sign::Rename)
            .keys("F2"),
        ];
        if let Some(page) = work.page {
            first.push(
                self.item("page", "Show its page", cx, move |s, _, cx| {
                    s.go_to(page, cx)
                })
                .sign(Sign::Page),
            );
        }
        let last = work.said().and_then(|i| match &i.body {
            protocol::ItemBody::Agent { markdown } => Some(markdown.clone()),
            _ => None,
        });
        if let Some(last) = last.filter(|l| !l.is_empty()) {
            first.push(
                self.item("copy", "Copy its last answer", cx, move |s, _, cx| {
                    s.copy_words(last.clone(), cx)
                })
                .sign(Sign::Copy),
            );
        }
        let mut last = vec![];
        if work.works() {
            last.push(
                self.item("stop", "Stop", cx, move |s, _, cx| s.halt_session(card, cx))
                    .sign(Sign::Stop),
            );
        }
        if !work.kept.is_empty() {
            let forget = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                s.session_layer
                    .update(cx, |l, cx| l.change(card, |w| w.kept.forget(), cx));
                s.notice("It asks before every command again.", cx);
            };
            last.push(self.item("forget", "Ask again about every command", cx, forget));
        }
        last.push(
            self.item("away", "Put away", cx, move |s, _, cx| s.put_away(card, cx))
                .sign(Sign::Delete)
                .keys(if cfg!(windows) { "Delete" } else { "⌫" }),
        );
        Some(menu.group(first).group(last))
    }

    /// Goes to where it lies, from wherever the person is.
    pub(in crate::shell) fn reach_session(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.place != Place::Canvas {
            self.go_back(window, cx);
        }
        self.session_layer.update(cx, |l, cx| l.open(None, cx));
        self.choose_session(Some(card), window, cx);
        self.show_session(card, cx);
    }

    pub(in crate::shell) fn name_session(
        &mut self,
        card: CardId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let (Some(outside), Some(key)) =
            (self.connected.outside.clone(), self.working.key_of(card))
        else {
            return;
        };
        let was = self
            .session_layer
            .read(cx)
            .work(card)
            .map(|w| w.title.clone());
        let titled = move |s: &mut Self, title: SharedString, cx: &mut Context<Self>| {
            s.session_layer
                .update(cx, |l, cx| l.change(card, |w| w.title = title, cx));
            s.tell_sessions(cx);
            cx.notify();
        };
        titled(self, name.clone().into(), cx);
        cx.spawn(async move |this, cx| {
            if outside.rename(key, name).await.is_err() {
                let _ = this.update(cx, |s, cx| {
                    if let Some(was) = was {
                        titled(s, was, cx);
                    }
                    s.notice("It can’t be called that.", cx);
                });
            }
        })
        .detach();
    }

    /// Takes it out of the workspace. What it did to the files stays, and it
    /// can be brought back.
    pub(in crate::shell) fn put_away(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(key)) =
            (self.connected.outside.clone(), self.working.key_of(card))
        else {
            return;
        };
        let here = self.working.live.get(&card).is_some_and(|l| l.here);
        if !self.visit_over(card) {
            self.stop_visit(card);
        }
        cx.spawn(async move |this, cx| {
            if here {
                let _ = outside.act(key, Action::Finish).await;
            }
            let away = outside.archive(key, true).await.is_ok();
            let _ = this.update(cx, |s, cx| {
                s.notice(
                    match away {
                        true => "Put away. It is still under the agents in the bar below.",
                        false => "It could not be put away just now.",
                    },
                    cx,
                );
                s.read_sessions(cx);
            });
        })
        .detach();
    }

    pub(super) fn bring_back(&mut self, n: usize, cx: &mut Context<Self>) {
        let (Some(outside), Some(earlier)) =
            (self.connected.outside.clone(), self.working.earlier.get(n))
        else {
            return;
        };
        let key = earlier.key;
        self.working.shows = Some(key.run);
        cx.spawn(async move |this, cx| {
            let back = outside.archive(key, false).await.is_ok();
            let _ = this.update(cx, |s, cx| {
                if !back {
                    s.notice("It could not be brought back just now.", cx);
                }
                s.read_sessions(cx);
            });
        })
        .detach();
    }

    /// The ones that were put away, for the menu of the agents.
    pub(in crate::shell) fn earlier_sessions(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let each = self.working.earlier.iter().enumerate();
        each.map(|(n, earlier)| {
            let maker = earlier.maker;
            self.item(
                ("earlier", n),
                super::field::clip(&earlier.title),
                cx,
                move |s, _, cx| s.bring_back(n, cx),
            )
            .lead(zephium_ui::maker::MakerMark::new(maker).size(zephium_ui::tokens::size::icon_s()))
        })
        .collect()
    }
}
