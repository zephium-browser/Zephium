//! The services one has a key of one's own for: which there are, whether each
//! still answers, and the model chosen from it.

use std::borrow::Cow;
use zephium_core::work::model::WorkModelProvider as Service;
use zephium_host::settings::services::{key_page, known, named, Ask, Offer, Reply, SERVICES};
use zephium_ui::maker::MakerMark;
use zephium_ui::parts::{RunMark, RunState};

use super::*;
use crate::shell::field::models::maker;

/// The most models listed at once. Words find the others.
const LISTED: usize = 8;

/// What a service said the last time it was asked.
enum Said {
    Asked(#[allow(dead_code)] gpui::Task<()>),
    Works(Vec<Offer>),
    No(&'static str),
}

#[derive(Default)]
pub(super) struct State {
    held: Vec<Service>,
    reading: Option<gpui::Task<()>>,
    problem: Option<&'static str>,
    said: Vec<(Service, Said)>,
    /// The service a key is being written for.
    adding: Option<(Service, Entity<InputState>)>,
    keeping: Option<gpui::Task<()>>,
    refused: Option<&'static str>,
    /// The one whose models are listed, and the line that narrows them.
    open: Option<(Service, Entity<InputState>, gpui::Subscription)>,
    /// What the connection that is written out whole said.
    own: Option<Said>,
}

/// One service with a key, and the models that can answer with it.
pub(in crate::shell) struct Held<'a> {
    pub of: Service,
    pub offers: Cow<'a, [Offer]>,
    /// Whether the service itself said them. Else they are the ones that are
    /// known here.
    pub asked: Asked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Asked {
    Not,
    Now,
    Done,
    No(&'static str),
}

impl State {
    fn say(&mut self, of: Service, said: Said) {
        self.said.retain(|(one, _)| *one != of);
        self.said.push((of, said));
    }
    fn said(&self, of: Service) -> Option<&Said> {
        self.said.iter().find(|(one, _)| *one == of).map(|(_, s)| s)
    }
    /// What was being written or looked at is let go.
    pub fn leave(&mut self) {
        self.adding = None;
        self.keeping = None;
        self.refused = None;
        self.open = None;
    }
    /// What the pictures show, without a key.
    #[cfg(test)]
    pub fn pretend(&mut self, held: Vec<Pretended>) {
        self.held = held.iter().map(|(of, _)| *of).collect();
        let said = held.into_iter().filter_map(|(of, said)| {
            Some((
                of,
                match said? {
                    Ok(offers) => Said::Works(offers),
                    Err(why) => Said::No(why),
                },
            ))
        });
        self.said = said.collect();
    }
}

/// A service with a key, and what it said when it was asked.
#[cfg(test)]
pub(in crate::shell) type Pretended = (Service, Option<Result<Vec<Offer>, &'static str>>);

const WORDS: &str = "agent model service provider api key own test";

impl Shell {
    /// Every service with a key of the person's own.
    pub(in crate::shell) fn own_keys(&self) -> impl Iterator<Item = Held<'_>> {
        let state = &self.everyday.settings.services;
        state.held.iter().map(|of| {
            let known = || Cow::Owned(known(*of));
            let (offers, asked) = match state.said(*of) {
                Some(Said::Works(offers)) => (Cow::Borrowed(&offers[..]), Asked::Done),
                Some(Said::Asked(_)) => (known(), Asked::Now),
                Some(Said::No(why)) => (known(), Asked::No(why)),
                None => (known(), Asked::Not),
            };
            Held {
                of: *of,
                offers,
                asked,
            }
        })
    }

    /// Which services have a key. That reads no key.
    pub(in crate::shell) fn read_services(&mut self, cx: &mut Context<Self>) {
        // What the pictures pretend isn't asked for.
        if !self.store.link.keeps_secrets() || self.everyday.settings.services.reading.is_some() {
            return;
        }
        let asked = self.store.link.services(Ask::Look);
        self.everyday.settings.services.reading = Some(cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(asked).await;
            let reply = reply.unwrap_or(Err("Couldn’t read which keys there are."));
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.everyday.settings.services;
                state.reading = None;
                state.problem = None;
                match reply {
                    Ok(Reply::Held(held)) => state.held = held,
                    Ok(_) => {}
                    Err(why) => state.problem = Some(why),
                }
                cx.notify();
            });
        }));
    }

    pub(in crate::shell) fn test_service(&mut self, of: Service, cx: &mut Context<Self>) {
        let asked = self.store.link.services(Ask::Test(of));
        let task = cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(asked).await;
            let reply = reply.unwrap_or(Err("The service couldn’t be asked."));
            let _ = this.update(cx, |this, cx| {
                let said = match reply {
                    Ok(Reply::Offers(_, offers)) => Said::Works(offers),
                    Ok(_) => return,
                    Err(why) => Said::No(why),
                };
                this.everyday.settings.services.say(of, said);
                cx.notify();
            });
        });
        self.everyday.settings.services.say(of, Said::Asked(task));
        cx.notify();
    }

    fn remove_service(&mut self, of: Service, cx: &mut Context<Self>) {
        let asked = self.store.link.services(Ask::Remove(of));
        self.everyday.settings.services.reading = Some(cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(asked).await;
            let reply = reply.unwrap_or(Err("Couldn’t remove the key."));
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.everyday.settings.services;
                state.reading = None;
                match reply {
                    Ok(Reply::Held(held)) => {
                        state.held = held;
                        state.said.retain(|(one, _)| *one != of);
                        state.open = None;
                        // Nobody answers with a key that is gone.
                        let now = this.word(P::AnswerModel, "");
                        if named(&now).is_some_and(|(one, _)| one == of) {
                            this.set(P::AnswerModel, V::Text(String::new()), cx);
                        }
                    }
                    Ok(_) => {}
                    Err(why) => this.notice(why, cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(in crate::shell) fn write_key(
        &mut self,
        of: Service,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(self.tr("API key"))
                .masked(true)
        });
        line.update(cx, |line, cx| line.focus(w, cx));
        // One form at a time.
        self.everyday.settings.account.leave_form();
        let state = &mut self.everyday.settings.services;
        state.adding = Some((of, line));
        state.refused = None;
        state.open = None;
        cx.notify();
    }

    fn keep_key(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.everyday.settings.services;
        let Some((of, line)) = &state.adding else {
            return;
        };
        if state.keeping.is_some() {
            return;
        }
        let of = *of;
        let key = line.read(cx).text().to_string();
        let asked = self.store.link.services(Ask::Keep(of, key));
        state.refused = None;
        state.keeping = Some(cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(asked).await;
            let reply = reply.unwrap_or(Err("Couldn’t save the key."));
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.everyday.settings.services;
                state.keeping = None;
                match reply {
                    Ok(Reply::Offers(_, offers)) => {
                        state.adding = None;
                        if !state.held.contains(&of) {
                            state.held.push(of);
                            state
                                .held
                                .sort_by_key(|of| SERVICES.iter().position(|one| one == of));
                        }
                        state.say(of, Said::Works(offers));
                    }
                    Ok(_) => {}
                    Err(why) => state.refused = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Lists its models under it. They are asked for when they are wanted.
    pub(super) fn open_service(&mut self, of: Service, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.everyday.settings.services;
        if state.open.take_if(|(open, ..)| *open == of).is_some() {
            return cx.notify();
        }
        let line = cx.new(|cx| InputState::new(w, cx).placeholder(self.tr("Find a model")));
        let changed = cx.subscribe(&line, |_, _, _: &InputEvent, cx| cx.notify());
        let state = &mut self.everyday.settings.services;
        state.open = Some((of, line, changed));
        if !matches!(state.said(of), Some(Said::Works(_) | Said::Asked(_))) {
            self.test_service(of, cx);
        }
        cx.notify();
    }

    pub(super) fn service_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let state = &self.everyday.settings.services;
        if !self.keeps_keys() {
            return Vec::new();
        }
        let mut rows: Vec<Row> = Vec::new();
        for (n, of) in state.held.iter().copied().enumerate() {
            let adding = state.adding.as_ref().filter(|(one, _)| *one == of);
            let row = match adding {
                Some((_, line)) => self.key_form(of, line, cx),
                None => self.service_row(n, of, cx),
            };
            rows.push((format!("{WORDS} {}", maker(of).name()), row));
        }
        // One that isn't there yet stands below them until its key is kept.
        let new = state.adding.as_ref();
        if let Some((of, line)) = new.filter(|(of, _)| !state.held.contains(of)) {
            let row = self.key_form(*of, line, cx);
            rows.push((format!("{WORDS} {}", maker(*of).name()), row));
        }
        rows
    }

    /// The services that have no key yet, to add one.
    pub(super) fn new_services(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let held = &self.everyday.settings.services.held;
        let rest = SERVICES.into_iter().filter(|of| !held.contains(of));
        rest.map(|of| {
            MenuItem::new(("new-service", of as usize), maker(of).name())
                .on_press(act(cx, move |this, w, cx| this.write_key(of, w, cx)))
        })
        .collect()
    }

    pub(super) fn services_problem(&self) -> Option<&'static str> {
        self.everyday.settings.services.problem
    }

    fn service_row(&self, n: usize, of: Service, cx: &Context<Self>) -> AnyElement {
        let state = &self.everyday.settings.services;
        let name = maker(of).name();
        let chosen = named(&self.word(P::AnswerModel, ""));
        let chosen = chosen.filter(|(one, _)| *one == of).map(|(_, model)| model);
        let said = state.said(of);
        let works = match said {
            Some(Said::Works(offers)) => match offers.len() {
                0 => Some("The key works.".to_owned()),
                1 => Some("The key works, for 1 model.".to_owned()),
                n => Some(format!("The key works, for {n} models.")),
            },
            _ => None,
        };
        let about = match (chosen, works) {
            (Some(model), Some(works)) => format!("{model} answers. {works}"),
            (Some(model), None) => format!("{model} answers."),
            (None, Some(works)) => works,
            (None, None) => "The key is kept by your system.".to_owned(),
        };
        let open = state.open.as_ref().filter(|(one, ..)| *one == of);
        let asked = matches!(said, Some(Said::Asked(_)));
        let more = Menu::new(("service-menu", n), size::kept() * 1.7).group(vec![
            MenuItem::new(("service-change", n), "Change the key…")
                .on_press(act(cx, move |this, w, cx| this.write_key(of, w, cx))),
            MenuItem::new(("service-remove", n), "Remove…").on_press(act(
                cx,
                move |this, w, cx| {
                    this.confirm_change(
                        w,
                        format!("Remove your key for {name} from this computer?"),
                        "Remove",
                        move |this, cx| this.remove_service(of, cx),
                        cx,
                    )
                },
            )),
        ]);
        let controls = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .child(
                Button::new(("service-test", n), "Test")
                    .kind(ButtonKind::Bare)
                    .busy(asked.then_some(Turning::Going))
                    .on_press(act(cx, move |this, _, cx| this.test_service(of, cx))),
            )
            .child(
                Button::new(
                    ("service-models", n),
                    match open {
                        Some(_) => "Close",
                        None => "Models",
                    },
                )
                .on_press(act(cx, move |this, w, cx| this.open_service(of, w, cx))),
            )
            .child(
                Opens::new(
                    ("service-more", n),
                    move |open, press| {
                        Button::icon(("service-more-button", n), Sign::More, "More")
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(more),
                )
                .anchor(gpui::Anchor::TopRight),
            );
        let row = SettingRow::new(("service", n), name)
            .lead(MakerMark::new(maker(of)).size(size::icon_l()))
            .about(about)
            .error(match said {
                Some(Said::No(why)) => Some(*why),
                _ => None,
            })
            .control(controls);
        match open {
            Some((_, line, _)) => row.under(self.service_models(said, line, cx)),
            None => row,
        }
        .into_any_element()
    }

    fn service_models(
        &self,
        said: Option<&Said>,
        line: &Entity<InputState>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let offers = match said {
            Some(Said::Works(offers)) => offers,
            Some(Said::Asked(_)) => {
                let mark = RunMark::new(RunState::Working(Turning::Going));
                return div().py(space::s8()).child(mark).into_any_element();
            }
            _ => return div().into_any_element(),
        };
        let words = line.read(cx).value().trim().to_lowercase();
        let fits = |offer: &&Offer| {
            let name = format!("{} {}", offer.name, offer.id).to_lowercase();
            words.split_whitespace().all(|word| name.contains(word))
        };
        let now = self.word(P::AnswerModel, "");
        let all = offers.iter().filter(fits).count();
        let look = cx.look();
        let rows = offers.iter().filter(fits).take(LISTED).enumerate();
        let rows = rows.map(|(n, offer)| {
            let on = offer.id == now;
            let id = offer.id.clone();
            let tick = Glyph::new(Sign::Tick).size(size::icon_s());
            let row = ListRow::new(("service-model", n), offer.name.clone())
                .chosen(on)
                .on_press(act(cx, move |this, _, cx| {
                    this.set(P::AnswerModel, V::Text(id.clone()), cx);
                    cx.notify();
                }));
            match on {
                true => row.end(tick.color(look.ink.primary)),
                false => row,
            }
        });
        let rest = match all {
            0 => Some("No model of this name.".to_owned()),
            n if n > LISTED => Some(format!("{} more. Write a name to find one.", n - LISTED)),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap(space::s2())
            .when(offers.len() > LISTED, |el| {
                let find = TextField::new(line, "Find a model", size::kept() * 2.2);
                el.child(div().pb(space::s6()).child(find))
            })
            .children(rows)
            .children(rest.map(|words| {
                let words = div().px(space::s8()).child(words);
                words.step(text::small()).text_color(look.ink.secondary)
            }))
            .into_any_element()
    }

    fn key_form(&self, of: Service, line: &Entity<InputState>, cx: &Context<Self>) -> AnyElement {
        let state = &self.everyday.settings.services;
        let busy = state.keeping.is_some();
        let page = key_page(of).unwrap_or_default();
        let field = TextField::new(line, "API key", size::kept() * 2.2);
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::s8())
            .child(field)
            .child(
                Button::new("keep-key", "Save")
                    .kind(ButtonKind::Main)
                    .busy(busy.then_some(Turning::Going))
                    .on_press(act(cx, |this, _, cx| this.keep_key(cx))),
            )
            .child(
                Button::new("leave-key", self.tr("Cancel"))
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |this, _, cx| {
                        let state = &mut this.everyday.settings.services;
                        state.adding = None;
                        state.keeping = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("key-page", "Get a key")
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, move |this, w, cx| {
                        let title = maker(of).name().into();
                        this.open_from_place(page.into(), title, w, cx);
                    })),
            );
        SettingRow::new("service-key", maker(of).name())
            .lead(MakerMark::new(maker(of)).size(size::icon_l()))
            .about("Your questions and the pages you share go straight there. It is asked once whether it takes the key, which costs nothing.")
            .error(state.refused)
            .under(controls)
            .into_any_element()
    }

    /// Whether the connection that is written out whole answers.
    pub(super) fn test_own(&mut self, cx: &mut Context<Self>) {
        let asked = self.store.link.services(Ask::TestOwn);
        let task = cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(asked).await;
            let reply = reply.unwrap_or(Err("The service couldn’t be asked."));
            let _ = this.update(cx, |this, cx| {
                this.everyday.settings.services.own = Some(match reply {
                    Ok(_) => Said::Works(Vec::new()),
                    Err(why) => Said::No(why),
                });
                cx.notify();
            });
        });
        self.everyday.settings.services.own = Some(Said::Asked(task));
        cx.notify();
    }

    /// What it said: that it is being asked, that it answers, or why not.
    pub(super) fn own_said(&self) -> (bool, bool, Option<&'static str>) {
        match &self.everyday.settings.services.own {
            None => (false, false, None),
            Some(Said::Asked(_)) => (true, false, None),
            Some(Said::Works(_)) => (false, true, None),
            Some(Said::No(why)) => (false, false, Some(why)),
        }
    }
}
