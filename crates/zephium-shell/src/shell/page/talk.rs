//! Page questions are workspace runs rooted at the page card. The margin owns
//! editing and scroll position only. The run book owns every answer.
use super::*;
use crate::{
    model as m,
    pages::runs,
    shell::answer::{self, AnswerIntent, Now},
};
use gpui::{
    div, AppContext as _, Entity, InteractiveElement, KeyDownEvent, Pixels, ScrollHandle,
    StatefulInteractiveElement as _, Window,
};
use std::{rc::Rc, time::Instant};
use zephium_ui::{
    parts::{
        answer::{citation, Trace},
        inline::{self, InputEvent, TextareaState},
        ButtonKind, Lead, ListRow,
    },
    tokens::{motion, radius},
};

pub(in crate::shell) struct Talk {
    pub(in crate::shell) input: Entity<TextareaState>,
    _subscription: gpui::Subscription,
    scroll: ScrollHandle,
    /// The words of its answers that are marked.
    pub(in crate::shell) marks: zephium_ui::parts::answer::Marks,
    epoch: u64,
    /// Since when the page is being read, and what wakes the card to say so
    /// where it takes long.
    reads: (Instant, gpui::Task<()>),
    pub(in crate::shell) changed: bool,
    last: String,
    mentions: Vec<(CardId, String)>,
    pub(super) compare: Option<CardId>,
    shown: usize,
    requested: Vec<m::ResourceId>,
    #[cfg(debug_assertions)]
    pub(in crate::shell) sample: Option<(answer::AnswerView, String)>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) citation: crate::shell::check::Target,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) keep: crate::shell::check::Target,
}

#[derive(Clone, Copy, PartialEq)]
enum Actions {
    Live,
    Latest,
    Earlier,
}

#[derive(gpui::IntoElement)]
struct Answer {
    body: gpui::Div,
    actions: gpui::Div,
    latest: bool,
}

impl gpui::RenderOnce for Answer {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let handle = window
            .use_keyed_state("answer-focus", cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let show = self.latest || handle.contains_focused(window, cx);
        self.body.track_focus(&handle).group("talk-answer").child(
            self.actions
                .opacity(if show { 1. } else { 0. })
                .group_hover("talk-answer", |el| el.opacity(1.)),
        )
    }
}

fn same_page(address: Option<&str>, source: &str) -> bool {
    address.is_some_and(|url| url.split(['?', '#']).next() == source.split(['?', '#']).next())
}

impl Shell {
    pub(in crate::shell) fn talking_here(&self) -> bool {
        self.front.talk.is_some()
            && self.connected.agent.page.is_some()
            && self.connected.agent.page == self.open_page_id()
    }

    pub(in crate::shell) fn toggle_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.aside_out() {
            let written = self.writes_aside(w, cx);
            self.show_aside(false, cx);
            if self.front.tools.presented
                && !self.store.link.private
                && let Some(id) = self.front.card
            {
                let _ = self.pages.borrow().ask_page(id, PageAsk::EndAbout);
            }
            if written {
                self.return_focus(w, cx);
            }
        } else if self.open_page_id().is_some() {
            self.open_talk(w, cx)
        } else {
            self.field.close(w, cx);
            self.show_aside(true, cx);
            self.keep_speaking(w, cx);
            self.speak_here(w, cx);
        }
    }

    pub(in crate::shell) fn open_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        self.field.close(w, cx);
        let Some(id) = self.open_page_id() else {
            return self.notice("Open a page first.", cx);
        };
        if self.own_page().is_some() {
            return self.notice("The agent stays out of an extension’s page.", cx);
        }
        self.end_reading(cx);
        self.follow_page(cx);
        self.pages.borrow_mut().blur(id, &self.focus, w, cx);
        self.show_aside(true, cx);
        self.begin_talk(true, w, cx);
    }

    /// Turns the agent's card to the page in front. It takes the keyboard
    /// only from a person who asked for it.
    pub(in crate::shell) fn begin_talk(
        &mut self,
        writes: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_page_id().is_none() {
            return;
        }
        if let Some(talk) = &self.front.talk {
            if writes {
                talk.input.update(cx, |input, cx| input.focus(w, cx));
            }
            if self.front.tools.presented && !self.store.link.private {
                self.read_for_talk(cx);
            }
            return;
        }
        // What was being written goes along to the next page.
        let input = self.front.draft.take().unwrap_or_else(|| {
            cx.new(|cx| {
                TextareaState::new(w, cx)
                    .auto_grow(1, 6)
                    .submit_on_enter(true)
                    .placeholder("Ask about this page")
            })
        });
        if writes {
            input.update(cx, |input, cx| input.focus(w, cx));
        }
        let sub = cx.subscribe_in(&input, w, |this, editor, event: &InputEvent, w, cx| {
            if !this.front.talk.as_ref().is_some_and(|t| t.input == *editor) {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => this.ask_talk(w, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        self.front.talk = Some(Talk {
            input,
            _subscription: sub,
            scroll: ScrollHandle::new(),
            marks: Default::default(),
            epoch: 0,
            reads: (Instant::now(), self.say_if_long(cx)),
            changed: false,
            last: String::new(),
            mentions: vec![],
            compare: None,
            shown: 4,
            requested: vec![],
            #[cfg(debug_assertions)]
            sample: None,
            #[cfg(all(debug_assertions, feature = "check-app"))]
            citation: Default::default(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            keep: Default::default(),
        });
        self.refresh_talk(cx);
        cx.notify();
    }

    #[cfg(debug_assertions)]
    pub fn pretend_talk(
        &mut self,
        about: zephium_host::page_tools::About,
        sample: Option<(answer::AnswerView, String)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_talk(w, cx);
        if let Some(talk) = &mut self.front.talk {
            talk.sample = sample;
            let tools = Arc::make_mut(&mut self.front.tools);
            tools.about = Some(about);
            tools.presented = true;
            tools.epoch = 1;
        }
    }

    fn turns(&self, page: CardId) -> Vec<runs::Key> {
        let canvas = &self.store.state.canvas;
        let scope = canvas.scope;
        let Some(workspace) = scope.workspace else {
            return vec![];
        };
        canvas
            .run_cards
            .values()
            .rev()
            .filter_map(|c| {
                let CardKind::AgentSession(run) = c.kind else {
                    return None;
                };
                (c.origin == m::Origin::Card(page)).then_some(runs::Key {
                    profile: scope.profile,
                    space: scope.space,
                    workspace,
                    run,
                })
            })
            .take(answer::HISTORY)
            .collect()
    }

    fn say_if_long(&self, cx: &mut Context<Self>) -> gpui::Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::takes_long()).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
    }

    fn read_for_talk(&mut self, cx: &mut Context<Self>) -> bool {
        let wake = self.say_if_long(cx);
        if let Some(talk) = &mut self.front.talk {
            talk.reads = (Instant::now(), wake);
        }
        self.ask_page(PageAsk::About, cx)
    }

    pub(super) fn refresh_talk(&mut self, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        let Some(id) = self.open_page_id() else {
            return;
        };
        let epoch = self.front.tools.epoch;
        let Some(talk) = &self.front.talk else {
            return;
        };
        let shown = talk.shown;
        if self.front.tools.presented
            && epoch != 0
            && (epoch != talk.epoch || self.front.tools.needs_about())
            && !self.store.link.private
            && self.read_for_talk(cx)
            && let Some(talk) = &mut self.front.talk
        {
            talk.changed |= talk.epoch != 0 && talk.epoch != epoch;
            talk.epoch = epoch;
        }
        for key in self.turns(id).into_iter().take(shown) {
            if self.store.state.runs.entries.contains_key(&key.run) {
                continue;
            }
            if let Some(talk) = self.front.talk.as_mut()
                && !talk.requested.contains(&key.run)
            {
                talk.requested.push(key.run);
                self.enqueue(m::Ask::Run(runs::RunAsk::Inspect(key)));
            }
        }
    }

    pub(in crate::shell) fn ask_talk(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.submit_talk(None, w, cx)
    }

    pub(in crate::shell) fn submit_talk(
        &mut self,
        spoken: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.open_page_id() else {
            return;
        };
        let Some(talk) = &self.front.talk else { return };
        let typed = spoken.is_none();
        let mut words = spoken.unwrap_or_else(|| talk.input.read(cx).value().trim().to_owned());
        if let Some(condition) = crate::shell::watch::request(&words) {
            return self.watch_card(id, condition, None, w, cx);
        }
        if words.is_empty() {
            return;
        }
        if self.store.link.private {
            return self.notice("Agents are off in private windows.", cx);
        }
        if !self.front.tools.presented || self.front.tools.about.is_none() {
            return self.notice("Wait for the page to finish opening.", cx);
        }
        if self.connected.agent.start.is_some()
            || self.connected.agent.live
            || self.connected.workflow.busy()
        {
            return self.notice("Finish the current run first.", cx);
        }
        if words.len() > zephium_host::cards::runs::MOST_WORDS {
            return self.notice(super::super::connect::agent::TOO_LONG, cx);
        }
        let original = words.clone();
        let state = &self.store.state;
        let mut ids = vec![id];
        for (card, name) in &talk.mentions {
            if words.contains(&format!("@{name}")) && !ids.contains(card) {
                // A title is page text. Only a neutral ordinal may enter
                // the instruction, even when the person chose that title.
                words = words.replace(&format!("@{name}"), &format!("@{}", ids.len()));
                ids.push(*card);
            }
        }
        if talk.compare.is_some_and(|other| ids.contains(&other))
            && self.comparison_page(self.well().size.width).is_none()
        {
            return self.notice("Widen the window to show both pages.", cx);
        }
        let previous = self
            .turns(id)
            .iter()
            .filter_map(|k| state.runs.entries.get(&k.run))
            .find_map(|r| {
                (r.state == zephium_core::product::TaskState::Done)
                    .then_some(r.answer)
                    .flatten()
            });
        ids.extend(previous);
        let mut selected = Vec::new();
        for card in ids {
            let Some(&changed) = state.canvas.bindings.cards.get(&card) else {
                return self.notice("This card is no longer available.", cx);
            };
            selected.push(runs::Selection {
                card,
                changed,
                quote: None,
            });
        }
        if let Some(marked) = self
            .front
            .tools
            .about
            .as_ref()
            .and_then(|a| a.marked.as_ref())
        {
            selected[0].quote = Some(marked.to_string());
        }
        if let Some(talk) = &mut self.front.talk {
            talk.last = original;
            if typed {
                talk.mentions
                    .retain(|(_, n)| talk.last.contains(&format!("@{n}")));
                talk.input.update(cx, |i, cx| {
                    i.set_value("", w, cx);
                    i.focus(w, cx)
                });
            }
        }
        self.begin_agent(words, None, (selected, typed), w, cx);
    }

    fn talk_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &self.front.talk else { return };
        if e.keystroke.key == "tab"
            && !e.keystroke.modifiers.modified()
            && let Some(page) = self.open_page_id()
            && let Some((id, _)) = self
                .mention_choices(&t.input.read(cx).value(), page)
                .first()
        {
            self.add_mention(*id, w, cx);
            cx.stop_propagation();
            return;
        }
        if e.keystroke.key == "up"
            && !e.keystroke.modifiers.modified()
            && t.input.read(cx).value().is_empty()
        {
            let last = if t.last.is_empty() {
                self.open_page_id()
                    .and_then(|id| {
                        self.turns(id).into_iter().find_map(|k| {
                            self.store
                                .state
                                .runs
                                .entries
                                .get(&k.run)
                                .map(|r| r.words.clone())
                        })
                    })
                    .unwrap_or_default()
            } else {
                t.last.clone()
            };
            t.input.update(cx, |i, cx| i.set_value(last, w, cx));
            cx.stop_propagation();
        }
    }

    fn mention_choices(&self, words: &str, page: CardId) -> Vec<(CardId, String)> {
        let Some((before, after)) = words.rsplit_once('@') else {
            return vec![];
        };
        if !before.is_empty() && !before.ends_with(char::is_whitespace)
            || after.len() > 100
            || after.ends_with(char::is_whitespace)
        {
            return vec![];
        }
        let filter = after.to_lowercase();
        self.cards()
            .iter()
            .filter(|c| {
                c.id != page
                    && matches!(
                        c.kind,
                        CardKind::Page(_) | CardKind::Note(_) | CardKind::Task(_)
                    )
                    && !c.title.is_empty()
                    && c.title.to_lowercase().contains(&filter)
            })
            .take(5)
            .map(|c| (c.id, answer::short(&c.title, 60).to_string()))
            .collect()
    }

    fn add_mention(&mut self, id: CardId, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card(id) else { return };
        let other_page = matches!(card.kind, CardKind::Page(_));
        let name = answer::short(&card.title, 60).to_string();
        let Some(t) = &mut self.front.talk else {
            return;
        };
        let words = t.input.read(cx).value();
        let Some((before, _)) = words.rsplit_once('@') else {
            return;
        };
        t.mentions
            .retain(|(_, n)| before.contains(&format!("@{n}")));
        if t.mentions.len() >= 8 {
            return self.notice("Choose up to eight references.", cx);
        }
        if t.mentions
            .iter()
            .any(|(other, n)| n == &name && *other != id)
        {
            return self.notice("These cards have the same name. Choose just one.", cx);
        }
        if other_page {
            if t.mentions
                .iter()
                .any(|(other, _)| Some(*other) == t.compare && *other != id)
            {
                return self.notice("Compare with one other page at a time.", cx);
            }
            t.compare = Some(id);
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        let next = format!("{before}@{name} ");
        t.mentions.retain(|(card, _)| *card != id);
        t.mentions.push((id, name));
        t.input.update(cx, |i, cx| {
            i.set_value(next, w, cx);
            i.focus(w, cx);
        });
    }

    fn mention_rows(&self, words: &str, page: CardId, cx: &Context<Self>) -> Vec<ListRow> {
        self.mention_choices(words, page)
            .into_iter()
            .enumerate()
            .map(|(n, (id, name))| {
                ListRow::new(("talk-mention", n), name)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.add_mention(id, w, cx)))
            })
            .collect()
    }

    fn turn_body(
        &self,
        row: &runs::RunView,
        latest: Option<CardId>,
        page: CardId,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div().flex().flex_col().gap(space::s12()).flex_none();
        if let (Some(card), Some(doc)) = (row.answer, &row.document) {
            let view = self.answer_view(card, doc);
            body = body.child(self.talk_answer(
                page,
                &view,
                |index| doc.sources.get(index).map(|s| s.text.as_str()),
                if row.live {
                    Actions::Live
                } else if Some(card) == latest {
                    Actions::Latest
                } else {
                    Actions::Earlier
                },
                wide,
                cx,
            ));
        } else {
            body = body.child(div().step(text::title()).child(row.words.clone()));
        }
        if row.live
            && !row.streaming.is_empty()
            && row
                .document
                .as_ref()
                .is_none_or(|d| d.answer.blocks().is_empty())
        {
            body = body.child(div().step(text::reading()).child(row.streaming.to_string()));
        }
        if !row.live
            && row.state == zephium_core::product::TaskState::Waiting
            && row.error.is_none()
        {
            body = body.child(
                div()
                    .step(text::small())
                    .text_color(cx.look().ink.tertiary)
                    .child("Stopped"),
            );
        }
        if row.error.is_some() {
            body = body.child(
                div()
                    .step(text::small())
                    .child("Couldn’t finish this answer. Press ↑ to edit and try again."),
            );
        }
        body.into_any_element()
    }

    /// The answer with its places on this page numbered in the order they are
    /// relied on, and what leads to them: over a number the place is marked on
    /// the page, a press goes there.
    fn on_page<'a>(
        &self,
        page: CardId,
        view: &answer::AnswerView,
        passage: impl Fn(usize) -> Option<&'a str>,
        cx: &Context<Self>,
    ) -> (answer::AnswerView, Trace) {
        struct Place {
            card: Option<CardId>,
            url: String,
            quote: String,
            current: bool,
        }
        let address = self.page_address(page);
        let mut view = view.clone();
        let mut order = Vec::new();
        for n in view.blocks.iter().flat_map(answer::Block::citations) {
            if !order.contains(&n) {
                order.push(n);
            }
        }
        let mut places = std::collections::HashMap::new();
        for (at, n) in order.into_iter().enumerate() {
            let i = usize::from(n).wrapping_sub(1);
            let Some(s) = view.sources.get_mut(i) else {
                continue;
            };
            let (Some(url), Some(words)) = (s.url.clone(), passage(i)) else {
                continue;
            };
            let quote = words[..words.floor_char_boundary(2048)].to_owned();
            if s.card == Some(page) {
                s.site = (at + 1).to_string().into();
                s.title = answer::short(&quote, 180).into();
                s.icon = None;
            }
            places.insert(
                n,
                Place {
                    card: s.card,
                    current: same_page(address.as_deref(), &url),
                    url: url.to_string(),
                    quote,
                },
            );
        }
        let epoch = self.front.tools.epoch;
        let places = Rc::new(places);
        let (shell, hovers) = (cx.weak_entity(), cx.weak_entity());
        let known = places.clone();
        let marking = cx.weak_entity();
        let trace = Trace {
            marks: (self.front.talk.as_ref())
                .map(|talk| talk.marks.clone())
                .unwrap_or_default(),
            marking: Rc::new(move |cx| {
                let _ = marking.update(cx, |_, cx| cx.notify());
            }),
            lit: None,
            open: Rc::new(move |n, w, cx| {
                let Some(place) = places.get(&n) else { return };
                let _ = shell.update(cx, |s, cx| {
                    if Some(page) == place.card {
                        if !place.current {
                            return s.notice("This passage belongs to the previous page.", cx);
                        }
                        let quote = place.quote.clone();
                        let scroll = true;
                        s.ask_page(
                            PageAsk::Passage {
                                quote,
                                scroll,
                                epoch,
                            },
                            cx,
                        );
                    } else if let Some(card) = place.card.filter(|id| s.card(*id).is_some()) {
                        s.open_card(card, w, cx)
                    } else {
                        s.open_page(place.url.clone(), m::Origin::Field);
                    }
                });
            }),
            over: Rc::new(move |n, _w, cx| {
                let Some(place) = n.and_then(|n| known.get(&n)) else {
                    return;
                };
                if !place.current || place.card != Some(page) {
                    return;
                }
                let _ = hovers.update(cx, |s, cx| {
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if let Some(t) = &s.front.talk {
                        t.citation.set(Some(_w.mouse_position()));
                    }
                    let quote = place.quote.clone();
                    let scroll = false;
                    s.ask_page(
                        PageAsk::Passage {
                            quote,
                            scroll,
                            epoch,
                        },
                        cx,
                    );
                });
            }),
        };
        (view, trace)
    }

    /// The numbers under a part that was not written as a page.
    fn talk_links(
        &self,
        view: &answer::AnswerView,
        trace: &Trace,
        cx: &Context<Self>,
    ) -> Vec<Vec<AnyElement>> {
        let look = cx.look();
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let first = std::cell::Cell::new(false);
        let links = |block: &answer::Block| {
            let mut seen = Vec::new();
            for n in block.citations() {
                if !seen.contains(&n) {
                    seen.push(n);
                }
            }
            seen.into_iter()
                .filter_map(|n| Some((n, view.sources.get(usize::from(n).wrapping_sub(1))?)))
                .map(|(n, s)| {
                    let mark = citation(n, s.title.clone(), trace, &look);
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if let Some(t) = &self.front.talk
                        && !first.replace(true)
                    {
                        return crate::shell::check::locate(mark, t.citation.clone())
                            .into_any_element();
                    }
                    mark.into_any_element()
                })
                .collect()
        };
        view.blocks.iter().map(links).collect()
    }

    fn talk_answer<'a>(
        &self,
        page: CardId,
        view: &answer::AnswerView,
        passage: impl Fn(usize) -> Option<&'a str>,
        actions: Actions,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = view.card;
        let mut body = div().flex().flex_col().gap(space::s12()).flex_none();
        let source = view.sources.iter().rev().find(|s| s.card == Some(page));
        body = body.child(div().step(text::title()).child(view.asked.clone()));
        let (shown, trace) = self.on_page(page, view, passage, cx);
        let marks = match shown.blocks.iter().any(|b| b.written()) {
            true => vec![],
            false => self.talk_links(&shown, &trace, cx),
        };
        let parts = self.answer_layer.update(cx, |layer, cx| {
            layer.margin(&shown, wide.into(), trace, marks, cx)
        });
        body = body.children(parts);
        if actions != Actions::Live && !view.blocks.is_empty() {
            let mut words = view.kept();
            if let Some(source) = source
                && let Some(url) = &source.url
            {
                words.push_str(&format!("\n\n{}\n{url}", source.title));
            }
            let copy = Rc::new(words);
            let keep = if let Some(note) = self.kept_note(card) {
                Button::new("talk-note", "Kept")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.open_kept(note, w, cx)))
            } else {
                let words = copy.clone();
                Button::icon("talk-note", Sign::Note, "Keep as a note with source").on_press(
                    self.on_shell(cx, move |s, _, _| {
                        s.enqueue(m::Ask::KeepNote(card, words.to_string()));
                    }),
                )
            };
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let keep = if let Some(t) = &self.front.talk
                && actions == Actions::Latest
            {
                crate::shell::check::locate(keep, t.keep.clone()).into_any_element()
            } else {
                keep.into_any_element()
            };
            let title = view.asked.to_string();
            let buttons = div()
                .flex()
                .items_center()
                .gap(space::s4())
                .child(
                    Button::icon("talk-copy", Sign::Copy, "Copy answer with source").on_press(
                        self.on_shell(cx, move |s, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.to_string()));
                            s.confirmed("Answer copied", cx)
                        }),
                    ),
                )
                .child(keep)
                .child(
                    Button::icon("talk-task", Sign::Task, "Make a task from this answer").on_press(
                        self.on_shell(cx, move |_, _, cx| {
                            cx.emit(AnswerIntent::Task(card, title.clone()))
                        }),
                    ),
                );
            return Answer {
                body,
                actions: buttons,
                latest: actions == Actions::Latest,
            }
            .into_any_element();
        }
        body.into_any_element()
    }

    /// Beside a page the note opens in the sidebar, and the page stays.
    fn open_kept(&mut self, card: CardId, w: &mut Window, cx: &mut Context<Self>) {
        match self.card(card).map(|c| &c.kind) {
            Some(CardKind::Note(note)) if self.open_page_id().is_some() => {
                self.open_notebook(*note, Default::default(), w, cx)
            }
            _ => self.open_card(card, w, cx),
        }
    }

    pub(in crate::shell) fn kept_note(&self, answer: CardId) -> Option<CardId> {
        self.cards()
            .iter()
            .find(|c| matches!(c.kind, CardKind::Note(_)) && c.origin == m::Origin::Card(answer))
            .map(|c| c.id)
    }

    pub(in crate::shell) fn render_talk(
        &self,
        area: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = self.front.talk.as_ref()?;
        let page = self.open_page_id()?;
        let look = cx.look();
        let title = &self.card(page)?.title;
        let title = if title.trim().is_empty() {
            "Untitled page".to_owned()
        } else {
            title.clone()
        };
        let board = self.board.borrow();
        let site = board.faces.get(&page).and_then(|f| f.site.as_deref());
        let mark = board
            .icon(page, site)
            .map_or(Lead::Sign(Sign::Page), Lead::Picture);
        drop(board);
        // The face stands at its end.
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::field_bar())
            .pr(size::control_m() + space::s8())
            .gap(space::s8())
            .child(mark.draw(look.ink.secondary, &look))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .step(text::title())
                    .child(title),
            );
        let mut body = div().flex().flex_col().gap(space::s16()).py(space::s16());
        if let Some(talk) = &self.front.talk {
            talk.marks.anew(false);
        }
        let turns = self.turns(page);
        let empty = turns.is_empty();
        #[cfg(debug_assertions)]
        let empty = empty && t.sample.is_none();
        let tools = &self.front.tools;
        let stopped = self.page_state(page).is_some_and(|p| p.failed || p.gone);
        let can_ask = !self.store.link.private
            && !stopped
            && self.store.state.canvas.bindings.cards.contains_key(&page);
        let message = if self.store.link.private {
            Some("Agents are off in private windows. You can still find text on this page.")
        } else if !self.store.state.canvas.bindings.cards.contains_key(&page) {
            Some("This app has no workspace card. Open the page in a workspace to ask about it.")
        } else if stopped {
            Some("This page stopped. Copy its link or reload it to ask a question.")
        } else if tools.about.as_ref().is_some_and(|a| a.failure.is_some()) {
            Some("Couldn’t read this page. You can paste a passage below.")
        } else if tools.about.as_ref().is_some_and(|a| a.questions.is_empty()) {
            Some(
                if self
                    .page_address(page)
                    .is_some_and(|u| u.to_lowercase().contains(".pdf"))
                {
                    "This PDF has no readable text. Paste a passage to ask about it."
                } else {
                    "No readable text here. Paste a passage to ask about it."
                },
            )
        } else if tools.epoch == 0 && self.page_state(page).is_some_and(|p| !p.loading) {
            Some("This page isn’t ready to read. You can still copy its link.")
        } else if tools.about.is_none() {
            (t.reads.0.elapsed() >= motion::takes_long()).then_some("Reading the page…")
        } else {
            None
        };
        let pad = space::s16();
        let wide = area.width - pad * 2.;
        #[cfg(debug_assertions)]
        if let Some((view, quote)) = &t.sample {
            body = body.child(self.talk_answer(
                page,
                view,
                |_| Some(quote),
                Actions::Latest,
                wide,
                cx,
            ));
        }
        if turns.len() > t.shown {
            body = body.child(
                Button::new("earlier-talk", "Earlier questions")
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, |s, _, cx| {
                        if let Some(t) = &mut s.front.talk {
                            t.shown += 4;
                        }
                        s.refresh_talk(cx);
                        cx.notify();
                    })),
            );
        }
        let latest = turns
            .iter()
            .take(t.shown)
            .filter_map(|k| self.store.state.runs.entries.get(&k.run))
            .find(|row| {
                !row.live
                    && row
                        .document
                        .as_ref()
                        .is_some_and(|doc| !doc.answer.blocks().is_empty())
            })
            .and_then(|row| row.answer);
        let address = self.page_address(page);
        let mut previous = None;
        for key in turns.iter().take(t.shown).rev() {
            if let Some(row) = self.store.state.runs.entries.get(&key.run) {
                if let Some((url, title)) = row.document.as_ref().and_then(|doc| {
                    doc.sources
                        .iter()
                        .rev()
                        .find(|s| s.card == page)
                        .and_then(|s| s.page.as_ref())
                }) {
                    if !same_page(address.as_deref(), url) && !same_page(previous, url) {
                        body = body.child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .truncate()
                                .child(title.clone()),
                        );
                    }
                    previous = Some(url.as_str());
                }
                body = body.child(
                    div()
                        .id(gpui::SharedString::from(format!("talk-turn-{}", key.run)))
                        .role(gpui::Role::Article)
                        .flex_none()
                        .child(self.turn_body(row, latest, page, wide, cx)),
                );
            }
        }
        if self.talking_here() && self.connected.agent.start.is_some() {
            body = body.child(div().step(text::title()).child(t.last.clone()));
        }
        if t.changed && !empty {
            body = body.child(
                div()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child("The page changed. New questions use this page."),
            );
        }
        // Whoever opens it writes at its foot, so what it has to say first
        // stands there too.
        if empty && can_ask {
            body = body.min_h_full().pb(space::s2()).child(div().flex_grow(1.));
        }
        if let Some(message) = message {
            body = body.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .min_h(size::control_l())
                    .px(space::s8())
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(div().flex_1().min_w_0().child(message)),
            );
        }
        if can_ask && let Some(about) = &tools.about {
            if let Some(marked) = &about.marked {
                body =
                    body.child(
                        div()
                            .p(space::s12())
                            .rounded(radius::row())
                            .bg(look.fill.quiet)
                            .step(text::reading())
                            .child(answer::short(marked, 320))
                            .child(Button::new("watch-marked", "Watch this").on_press(
                                self.on_shell(cx, |s, w, cx| {
                                    if let Some(id) = s.open_page_id() {
                                        s.watch_card(id, "this changes", None, w, cx)
                                    }
                                }),
                            )),
                    );
            }
            if empty && !self.talking_here() && t.input.read(cx).value().is_empty() {
                let mut questions = div().flex_none().flex().flex_col();
                for (i, &question) in about.questions.iter().enumerate() {
                    questions = questions.child(ListRow::new(("ask-page", i), question).on_press(
                        self.on_shell(cx, move |s, w, cx| {
                            if let Some(t) = &s.front.talk {
                                t.input.update(cx, |i, cx| i.set_value(question, w, cx));
                            }
                            s.ask_talk(w, cx);
                        }),
                    ));
                }
                body = body.child(questions);
            }
        }
        let mut send = Button::icon("talk-send", Sign::Send, "Send question")
            .on_press(self.on_shell(cx, |s, w, cx| s.ask_talk(w, cx)));
        if self.talking_here()
            && let Some(r) = &self.running
        {
            let id = r.view.id;
            match &r.view.now {
                Now::Starting
                | Now::Working(_)
                | Now::Rests(_)
                | Now::NeedsPage(_)
                | Now::Stopping => {
                    send = Button::new("talk-stop", "Stop").on_press(
                        self.on_shell(cx, move |s, w, cx| {
                            s.run_intent(answer::RunIntent::Stop(id), w, cx)
                        }),
                    );
                }
                Now::Failed { what, .. } => {
                    body = body.child(div().step(text::small()).child(what.clone()))
                }
                Now::NotSetUp => {
                    body = body.child(
                        div()
                            .step(text::body())
                            .child("Set up the agent in Settings to ask about this page."),
                    )
                }
                _ => {}
            }
        }
        let at_end = t.scroll.max_offset().y + t.scroll.offset().y <= space::s2();
        if at_end {
            t.scroll.scroll_to_bottom();
        }
        let mut panel = div()
            .id("page-talk")
            .size_full()
            .px(pad)
            .pb(pad)
            .flex()
            .flex_col()
            .gap(space::s8())
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id("talk-reading")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&t.scroll)
                    .child(body),
            );
        if !at_end {
            let scroll = t.scroll.clone();
            panel = panel.child(
                Button::new("talk-end", "Jump to latest")
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, move |_, _, cx| {
                        scroll.scroll_to_bottom();
                        cx.notify();
                    })),
            );
        }
        if can_ask {
            panel = panel
                .children(self.mention_rows(&t.input.read(cx).value(), page, cx))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_end()
                        .gap(space::s8())
                        .rounded(radius::card())
                        .bg(look.fill.quiet)
                        .p(space::s8())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .capture_key_down(cx.listener(Self::talk_key))
                                .child(inline::composer(&t.input, "Ask about this page")),
                        )
                        .child(send),
                );
        }
        Some(panel.into_any_element())
    }
}
