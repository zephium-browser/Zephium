//! What an agent they talk to asks of this window: what only a window knows,
//! shows or can let go of. It is done with the window's own steps, as if they
//! had, and the answer says what came of it.

use gpui::{Context, Focusable as _, Window};
use tokio::sync::oneshot;
use zephium_canvas::model::{Point, Rect};
use zephium_core::ids::ResourceId;
use zephium_core::preferences::PreferenceValue;
use zephium_core::product::WorkspaceId;
use zephium_host::cards::runs::desk::{Front, Order, Said};
use zephium_host::cards::runs::own::{Is, Shelf, Thing};
use zephium_host::contract::Done;
use zephium_host::settings::SettingChange;

use super::field::Pick;
use super::over::commands::{self, Change, Here, Stand};
use super::places::{Act, Panel, SettingsGroup};
use super::{camera, canvas_id, join, Place, Shell};
use crate::model::{Ask, Bounds, CanvasBounds as _, CardId, CardKind, Intent, Open, Origin};

type Answer = oneshot::Receiver<Option<Done>>;

impl Shell {
    /// Takes what agents ask of this window, for as long as it is there.
    pub(super) fn take_orders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut orders) = self.store.link.orders() else {
            return;
        };
        self.orders = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(order) = orders.recv().await {
                let here = match order {
                    // What is opened behind has to be there before the last
                    // one comes to the front.
                    Order::Show(mut things, reply) => {
                        let mut opened = vec![];
                        let last = things.pop();
                        for thing in things {
                            let Some(url) = address(&thing) else { continue };
                            let asked = this.update(cx, |s, _| s.opens(url, thing.title, false));
                            let Ok(asked) = asked else { return };
                            opened.extend(asked.await.ok().flatten().and_then(place));
                        }
                        let Some(last) = last else { continue };
                        let shown = match address(&last) {
                            Some(url) => {
                                let asked = this.update(cx, |s, _| s.opens(url, last.title, true));
                                let Ok(asked) = asked else { return };
                                let done = asked.await.ok().flatten();
                                let new = done.and_then(place);
                                let _ = this.update_in(cx, |s, w, cx| s.settles(w, cx));
                                opened.extend(new);
                                let _ = reply.send(match new {
                                    Some(_) => Ok(opened),
                                    None => Err("It couldn’t be opened".into()),
                                });
                                continue;
                            }
                            None => this.update_in(cx, |s, w, cx| {
                                let away = match last.is {
                                    Some(Is::Card(room, _) | Is::Workspace(room)) => {
                                        Some(room) != s.workspace()
                                    }
                                    _ => false,
                                };
                                let shown = s.by_hand(w, cx, |s, w, cx| s.brings_up(last, w, cx));
                                if !away {
                                    s.settles(w, cx);
                                }
                                shown
                            }),
                        };
                        shown.map(|shown| drop(reply.send(shown.map(|()| opened))))
                    }
                    Order::Room { size, by, reply } => this.update(cx, |s, cx| {
                        let _ = reply.send(s.room_for(size, by, cx));
                    }),
                    Order::Stands(room, card) => this.update(cx, |s, cx| {
                        s.stands = Some((room, card));
                        s.comes_to_stand(cx);
                    }),
                    Order::Close(cards, reply) => {
                        let asked = this.update_in(cx, |s, w, cx| {
                            s.by_hand(w, cx, |s, w, cx| s.lets_go(cards, w, cx))
                        });
                        let Ok(asked) = asked else { return };
                        let done = match asked {
                            Some(done) => done.await.ok().flatten().is_some(),
                            None => false,
                        };
                        let _ = this.update_in(cx, |s, w, cx| s.settles(w, cx));
                        let why = "It has changes that are not saved. Say that they are asked here";
                        let _ = reply.send(done.then_some(()).ok_or_else(|| why.into()));
                        Ok(())
                    }
                    Order::Set(id, value, reply) => {
                        let asked = this.update(cx, |s, cx| s.sets(&id, &value, cx));
                        let Ok(asked) = asked else { return };
                        let _ = reply.send(match asked {
                            Ok((asked, was)) => {
                                let mut done = true;
                                for asked in asked {
                                    done &= asked.await.ok().flatten().is_some();
                                }
                                let now = this.update(cx, |s, _| s.setting(&id));
                                match (done, now) {
                                    (true, Ok(Some(now))) => Ok((now, was)),
                                    _ => Err("It couldn’t be saved".into()),
                                }
                            }
                            Err(why) => Err(why),
                        });
                        Ok(())
                    }
                    Order::Front(reply) => {
                        this.update(cx, |s, _| drop(reply.send(s.front_for_agents())))
                    }
                    Order::Settings(reply) => {
                        this.update(cx, |s, _| drop(reply.send(s.settings_for_agents())))
                    }
                    Order::Focus(minutes, words, reply) => this.update(cx, |s, cx| {
                        let _ = reply.send(s.focuses(minutes, words.trim(), cx));
                    }),
                };
                if here.is_err() {
                    return;
                }
            }
        }));
    }

    /// Does what an agent asked for. Whoever talks in the chat goes on there:
    /// only their own press takes the keyboard into a page.
    pub(super) fn by_hand<R>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> R,
    ) -> R {
        let nobody = self.focus.is_focused(w);
        self.companion.stays = self.speaks_here(w, cx) || self.companion.stays && nobody;
        let done = does(self, w, cx);
        self.stays_here(w, cx);
        done
    }

    /// What was left on the way had the keyboard taken from the chat, and
    /// nobody has it now.
    pub(super) fn stays_here(&self, w: &mut Window, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx).focus_handle(cx);
        let nobody = || {
            let has = w.focused(cx);
            has.is_none_or(|has| has == self.focus || has == canvas)
        };
        if self.companion.stays && nobody() {
            self.speak_here(w, cx);
        }
    }

    /// The same once all of it is there. What still moves says so itself.
    pub(super) fn settles(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stays_here(w, cx);
        if matches!(self.place, Place::Canvas | Place::Open(_)) {
            self.companion.stays = false;
        }
    }

    /// Asks, and tells whoever waits for it once the window has it too.
    fn asked_for(&self, ask: Ask) -> Answer {
        let (told, answer) = oneshot::channel();
        self.then(ask, move |_, done, _, cx| {
            let _ = told.send(done);
            cx.notify();
        });
        answer
    }

    pub(super) fn opens(&mut self, url: String, title: String, front: bool) -> Answer {
        let (told, answer) = oneshot::channel();
        let open = Intent::Open {
            content: Open::Page { url, title },
            origin: Origin::Field,
        };
        self.then_page(Ask::Edit(open), front, move |s, done, w, cx| {
            let _ = told.send(done.as_ref().map(|done| Done {
                #[cfg(feature = "measure")]
                timing: None,
                run: done.run,
                revision: done.revision,
                card: done.card,
                // The card is where the window is.
                workspace: s.workspace(),
                preview: None,
            }));
            if front {
                s.by_hand(w, cx, |s, w, cx| {
                    s.page_saved(Origin::Field, None, done, w, cx);
                });
            }
            cx.notify();
        });
        answer
    }

    /// The free place right of this card, or where they are, as near as there
    /// is room.
    fn room_for(&self, (wide, high): (u16, u16), by: Option<CardId>, cx: &gpui::App) -> Bounds {
        use zephium_canvas::model::search::{free_place, BESIDE};
        let size = Point::new(wide.into(), high.into());
        let canvas = self.canvas.read(cx);
        let laid = || self.cards().iter().filter(|card| self.laid(card));
        let origin = match laid().find(|card| Some(card.id) == by) {
            Some(card) => {
                let card = card.bounds.rect();
                Point::new(card.end().x + BESIDE, card.origin.y)
            }
            None => {
                let view = canvas.home().unwrap_or(canvas.camera());
                view.center - size.scaled(0.5)
            }
        };
        let search = self.search.read(cx);
        let mut taken = search.taken();
        taken.extend(search.bounds());
        taken.extend(laid().map(|card| card.bounds.rect()));
        taken.extend(self.answer_room(cx));
        taken.extend(self.connected.workflow.rect);
        taken.extend(self.day_rect());
        let wanted = Rect::new(origin.x, origin.y, size.x, size.y);
        Bounds::from_rect(free_place(wanted, &taken, BESIDE / 2.))
    }

    /// Shows what came to stand here once it is there. A page that is open
    /// stays in front, and they find it where they go back to.
    pub(crate) fn comes_to_stand(&mut self, cx: &mut Context<Self>) {
        let Some((room, card)) = self.stands else {
            return;
        };
        let here = self.workspace() == Some(room);
        if here && self.card(card).is_none() {
            return;
        }
        self.stands = None;
        if !here {
            return;
        }
        if self.place == Place::Canvas {
            return self.bring_into_view(card, cx);
        }
        let Some(came) = self.card(card) else { return };
        let by = came.origin.parent().and_then(|by| self.card(by));
        let both = by.filter(|by| self.laid(by)).into_iter().chain([came]);
        let rects = both.map(|card| card.bounds.rect());
        let (seen, area) = (rects.reduce(join), self.area());
        self.canvas.update(cx, |canvas, _| {
            let Some((home, seen)) = canvas.home().zip(seen) else {
                return;
            };
            if !camera::shows(home, seen, area) {
                let seen = seen.expand(Point::new(24., 24.));
                canvas.set_home(camera::reveal(home, seen, area));
            }
        });
    }

    /// The card of a note that lies in this workspace.
    pub(super) fn note_here(&self, note: ResourceId) -> Option<CardId> {
        let mut cards = self.cards().iter();
        let card = cards.find(|card| card.kind == CardKind::Note(note))?;
        Some(card.id)
    }

    /// Shows a card where it lies, also from a page that is open.
    pub(super) fn shows_there(&mut self, id: CardId, w: &mut Window, cx: &mut Context<Self>) {
        let card = self.card(id).map(|card| card.bounds.rect());
        let Some(card) = card.filter(|_| self.place != Place::Canvas) else {
            return self.go_to(id, cx);
        };
        self.go_back(w, cx);
        // A search has its own way to where it lies.
        if self.store.subject(id).is_some() {
            return self.go_to(id, cx);
        }
        let to = self.over_card(card);
        self.canvas.update(cx, |canvas, cx| {
            canvas.selection.select(canvas_id(id), false);
            canvas.back_to(to, cx);
            canvas.glide(to, cx);
        });
    }

    /// Brings something that is there already to the front.
    pub(super) fn brings_up(
        &mut self,
        thing: Thing,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Said<()> {
        let is = thing.is.ok_or("That can’t be shown")?;
        let pick = match is {
            Is::Card(room, card) if Some(room) == self.workspace() => Pick::Card(card),
            Is::Card(room, card) => Pick::Away(room, card),
            Is::Workspace(room) => Pick::Workspace(room),
            Is::Note(note) => Pick::Notebook(note),
            Is::Task(task) => {
                self.need_act(&Act::Task(task), w, cx);
                return Ok(());
            }
            Is::Agent(run) => {
                self.open_work(run, w, cx);
                return Ok(());
            }
            Is::Setting(_) | Is::Place(Shelf::Settings) => {
                self.show_settings(SettingsGroup::General, cx);
                return Ok(());
            }
            Is::Place(shelf) => {
                let panel = match shelf {
                    Shelf::Tasks | Shelf::Agents => Panel::Tasks,
                    Shelf::Notes => Panel::Notes,
                    Shelf::Time => Panel::Time,
                    Shelf::Bookmarks => Panel::Bookmarks,
                    Shelf::History => Panel::History,
                    Shelf::Downloads => Panel::Downloads,
                    Shelf::Settings | Shelf::Pages | Shelf::Workspaces => {
                        return Err("That is in the sidebar".into())
                    }
                };
                self.show_panel(Some(panel), cx);
                return Ok(());
            }
            Is::Project(_) => {
                self.show_panel(Some(Panel::Tasks), cx);
                return Ok(());
            }
            Is::Folder(_) => {
                self.show_panel(Some(Panel::Bookmarks), cx);
                return Ok(());
            }
            Is::Download(_) => {
                self.show_panel(Some(Panel::Downloads), cx);
                return Ok(());
            }
            Is::Page(_) | Is::Bookmark(..) | Is::Front => return Err("That can’t be shown".into()),
        };
        self.pick_spoken(pick, w, cx);
        Ok(())
    }

    /// Closes these pages. Nothing where they have to be asked first, which
    /// this window does.
    pub(super) fn lets_go(
        &mut self,
        cards: Vec<CardId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Answer> {
        if self.warn_pdf_close(&cards, w, cx) {
            return None;
        }
        // The page they look at has nothing to give way to: the canvas is
        // what comes then.
        if self.open_page_id().is_some_and(|id| cards.contains(&id))
            && self.successor(&cards).is_none()
        {
            self.go_back(w, cx);
        }
        self.closing_pages(&cards, w, cx);
        let (told, answer) = oneshot::channel();
        self.then(Ask::Remove(cards.clone()), move |s, done, _, cx| {
            for id in &cards {
                s.navigation.closing.remove(id);
            }
            let _ = told.send(done);
            cx.notify();
        });
        Some(answer)
    }

    fn front_for_agents(&self) -> Front {
        let id = self.open_page_id()?;
        let title = self.card(id).map(|card| card.title.to_string());
        let url = self.page_address(id)?;
        Some((id, self.workspace()?, url, title.unwrap_or_default()))
    }

    fn here_for_agents(&self) -> Here {
        let sites = &self.store.state.sites.value;
        let (page, focus) = self.over_front();
        Here {
            settings: self.store.state.settings.value.clone(),
            blocking: sites.enabled,
            paused: sites.exceptions.clone(),
            space: Some(self.store.scope().0.space),
            page,
            note: None,
            focus,
        }
    }

    /// Every setting that has a value, with what it is and can be.
    pub(super) fn settings_for_agents(&self) -> Vec<Thing> {
        let here = self.here_for_agents();
        let commands = commands::commands(&here).0;
        let ids = commands.into_iter().filter_map(|thing| match thing.what {
            zephium_find::What::Command(id) => Some((id, thing.name)),
            _ => None,
        });
        ids.filter_map(|(id, name)| stands(id, name, &here))
            .collect()
    }

    fn setting(&self, id: &str) -> Option<Thing> {
        let is = |thing: &Thing| matches!(&thing.is, Some(Is::Setting(of)) if of == id);
        self.settings_for_agents().into_iter().find(is)
    }

    /// Changes one, and says what it was before.
    pub(super) fn sets(
        &mut self,
        id: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) -> Said<(Vec<Answer>, Option<String>)> {
        let here = self.here_for_agents();
        let value = value.trim().to_lowercase();
        let look = ["look.light", "look.dark", "look.system"];
        let of_look = look.contains(&id);
        // One of the looks is always on, so going back is turning another on.
        let named = look
            .iter()
            .find(|look| look.ends_with(&format!(".{value}")));
        let id = named.filter(|_| of_look).copied().unwrap_or(id);
        let was = if of_look {
            let on = look
                .iter()
                .find(|look| commands::stand(look, &here) == Stand::On(true));
            on.map(|look| look.trim_start_matches("look.").to_owned())
        } else {
            match commands::stand(id, &here) {
                Stand::On(on) => Some(if on { "on" } else { "off" }.to_owned()),
                Stand::Is(_) => {
                    let mut all = commands::choices(id, &here).into_iter();
                    all.find(|(_, _, is)| *is).map(|(value, ..)| value)
                }
                _ => return Err("There is no such setting".into()),
            }
        };
        let change = match (value.as_str(), named.filter(|_| of_look)) {
            (_, Some(_)) | ("on" | "true" | "yes", _) => commands::change(id, Some(true), &here),
            ("off" | "false" | "no", _) => commands::change(id, Some(false), &here),
            _ => {
                let mut all = commands::choices(id, &here).into_iter();
                let of = all.find(|(of, name, _)| *of == value || name.to_lowercase() == value);
                of.and_then(|(of, ..)| commands::choose(id, &of))
            }
        };
        let asked = match change.ok_or("It can’t be set to that")? {
            Change::Set(set) => set
                .into_iter()
                .map(|(what, to): (_, PreferenceValue)| {
                    self.asked_for(Ask::Set(SettingChange::Set(what, to)))
                })
                .collect(),
            Change::Site(ask) => {
                let all = matches!(ask, zephium_host::sites::SiteAsk::Blocking(_));
                let (told, answer) = oneshot::channel();
                self.then(Ask::Site(ask), move |s, done, _, cx| {
                    // It was loaded the other way.
                    if done.is_some() && !all {
                        s.over_blocked(cx);
                    }
                    let _ = told.send(done);
                });
                vec![answer]
            }
            _ => return Err("It can’t be set from here".into()),
        };
        cx.notify();
        Ok((asked, was))
    }

    fn focuses(
        &mut self,
        minutes: Option<u32>,
        words: &str,
        cx: &mut Context<Self>,
    ) -> Said<String> {
        let runs = self.focus_runs();
        match words {
            "end" | "stop" if runs => {
                self.end_focus(cx);
                Ok("The focus round is over".into())
            }
            "rest" | "pause" | "go on" if runs => {
                self.toggle_focus(cx);
                let rests = self.focus_paused();
                Ok(if rests {
                    "Focus rests"
                } else {
                    "Focus goes on"
                }
                .into())
            }
            "end" | "stop" | "rest" | "pause" | "go on" => Err("No focus round runs".into()),
            _ if runs => Err(format!(
                "A round runs already, with {} minutes left",
                self.focus_minutes_left()
            )),
            _ => {
                let minutes = minutes.map_or(self.focus_minutes(), |m| m.min(240) as u16);
                self.start_focus(minutes, None, cx);
                Ok(format!("{minutes} minutes of focus"))
            }
        }
    }
}

/// The address of what is not open yet.
fn address(thing: &Thing) -> Option<String> {
    match &thing.is {
        Some(Is::Page(url) | Is::Bookmark(_, url)) => Some(url.clone()),
        _ => None,
    }
}

fn place(done: Done) -> Option<(WorkspaceId, CardId)> {
    done.workspace.zip(done.card)
}

fn stands(id: &'static str, name: String, here: &Here) -> Option<Thing> {
    let facts = match commands::stand(id, here) {
        Stand::On(on) => format!("{} | on, off", if on { "on" } else { "off" }),
        Stand::Is(is) => {
            let all = commands::choices(id, here).into_iter();
            let all = all.map(|(_, name, _)| name).collect::<Vec<_>>();
            format!("{is} | {}", all.join(", "))
        }
        Stand::Left(..) | Stand::None => return None,
    };
    Some(Thing {
        is: Some(Is::Setting(id.to_owned())),
        title: name,
        facts,
        url: None,
        text: String::new(),
    })
}
