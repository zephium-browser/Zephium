//! Two agents in one folder write over each other. So a person is told before
//! a second one starts, and may let it wait for the first.

use std::path::{Path, PathBuf};

use zephium_core::product::{Along, Doer, ResourceId};

use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Typed as _};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::start::Starting;
use super::*;

/// One that starts as soon as another is done.
pub(super) struct Held {
    after: CardId,
    folder: PathBuf,
    begins: Begins,
}

enum Begins {
    Session(Box<Starting>),
    /// A task that is given away then.
    Task(ResourceId, SharedString, Doer, Vec<Along>),
}

/// The same, as it stands below the one it waits for.
#[derive(Clone)]
pub(in crate::shell) struct Next {
    provider: protocol::Provider,
    words: SharedString,
}

/// Folders as they really are, looked up once: this is asked while drawing.
#[derive(Default)]
pub(super) struct Real(std::cell::RefCell<HashMap<PathBuf, PathBuf>>);

impl Real {
    fn of(&self, folder: &Path) -> PathBuf {
        if let Some(known) = self.0.borrow().get(folder) {
            return known.clone();
        }
        let real = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
        let known = (folder.to_owned(), real.clone());
        self.0.borrow_mut().extend([known]);
        real
    }
}

/// Whether what one writes can be in the way of the other.
fn meets(one: &Path, other: &Path) -> bool {
    one.starts_with(&other) || other.starts_with(&one)
}

impl Shell {
    /// Who is at work in this folder now, and at what.
    pub(in crate::shell) fn works_in(
        &self,
        folder: &Path,
        cx: &gpui::App,
    ) -> Option<(CardId, SharedString, SharedString)> {
        let layer = self.session_layer.read(cx);
        let real = &self.working.real;
        let folder = real.of(folder);
        let mut works = layer.works.iter();
        works.find_map(|work| {
            let live = self.working.live.get(&work.card);
            let there = work.root.as_deref();
            let there = there.or_else(|| live.and_then(|l| l.folder.as_deref()))?;
            let busy = work.works() || work.request().is_some();
            (busy && meets(&real.of(there), &folder)).then(|| {
                let title = super::field::clip(&work.title);
                (work.card, work.who.clone(), title.into())
            })
        })
    }

    /// Lets it wait for the one that is at work there.
    pub(super) fn hold_start(&mut self, start: Starting, after: CardId, cx: &mut Context<Self>) {
        self.working.held.push(Held {
            after,
            folder: start.folder.clone(),
            begins: Begins::Session(Box::new(start)),
        });
        self.tell_held(cx);
    }

    /// The same for a task that goes to an agent.
    pub(in crate::shell) fn hold_task(
        &mut self,
        after: CardId,
        (task, title): (ResourceId, SharedString),
        doer: Doer,
        without: Vec<Along>,
        cx: &mut Context<Self>,
    ) {
        let Doer::Coding { folder, .. } = &doer else {
            return;
        };
        self.working.held.push(Held {
            after,
            folder: folder.clone(),
            begins: Begins::Task(task, title, doer, without),
        });
        self.notice("It starts as soon as the other one is done.", cx);
        self.tell_held(cx);
    }

    fn begin_held(&mut self, held: Held, cx: &mut Context<Self>) {
        match held.begins {
            Begins::Session(start) => self.launch_session(*start, cx),
            Begins::Task(task, _, doer, without) => self.give_parts(task, doer, without, cx),
        }
    }

    fn next_one(&self, held: &Held) -> Option<Next> {
        Some(match &held.begins {
            Begins::Session(start) => Next {
                provider: start.provider.clone(),
                words: start.words.clone().into(),
            },
            Begins::Task(_, title, doer, _) => Next {
                provider: zephium_host::cards::outside::handed::agent(doer)?,
                words: title.clone(),
            },
        })
    }

    fn tell_held(&mut self, cx: &mut Context<Self>) {
        let held = self.working.held.iter();
        let held = held.filter_map(|h| Some((h.after, self.next_one(h)?)));
        let held: Vec<_> = held.collect();
        self.session_layer.update(cx, |l, cx| {
            for work in &mut l.works {
                let mine = held.iter().filter(|h| h.0 == work.card);
                work.next = mine.map(|h| h.1.clone()).collect();
            }
            cx.notify();
        });
        cx.notify();
    }

    fn take_held(&mut self, card: CardId, n: usize, cx: &mut Context<Self>) -> Option<Held> {
        let mut each = self.working.held.iter().enumerate();
        let (at, _) = each.by_ref().filter(|(_, h)| h.after == card).nth(n)?;
        let held = self.working.held.remove(at);
        self.tell_held(cx);
        Some(held)
    }

    /// The person does not want it to wait any longer, or not to start.
    pub(super) fn settle_held(
        &mut self,
        card: CardId,
        n: usize,
        begins: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(held) = self.take_held(card, n, cx)
            && begins
        {
            self.begin_held(held, cx);
        }
    }

    /// Starts those whose turn it is, one in a folder.
    pub(super) fn start_held(&mut self, cx: &mut Context<Self>) {
        while !self.working.starting {
            let mut held = self.working.held.iter();
            let Some(at) = held.position(|h| self.works_in(&h.folder, cx).is_none()) else {
                return;
            };
            let held = self.working.held.remove(at);
            self.tell_held(cx);
            let task = matches!(held.begins, Begins::Task(..));
            self.begin_held(held, cx);
            // It is at work a moment later, and only then in the way.
            if task {
                return;
            }
        }
    }

    /// Says in the field that somebody works there, before anything starts.
    pub(super) fn meets_line(&self, new: &New, cx: &Context<Self>) -> Option<AnyElement> {
        let (_, who, title) = self.works_in(new.folder.as_deref()?, cx)?;
        let look = cx.look();
        let words = format!(
            "{who} is at work in this folder, on “{title}”. Two at once can write over each other."
        );
        Some(
            div()
                .px(space::s4())
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(words)
                .into_any_element(),
        )
    }
}

impl SessionLayer {
    /// Those that start once this one is done.
    pub(super) fn next(&self, work: &Work, s: Scale, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let card = work.card;
        let each = work.next.iter().enumerate();
        each.map(|(n, next)| {
            let (maker, who) = known(&next.provider);
            let now = self.tells(move || SessionIntent::Next(card, n, true), cx);
            let not = self.tells(move || SessionIntent::Next(card, n, false), cx);
            let way = |key, name: &'static str| {
                Button::new((key, n), name)
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
            };
            div()
                .flex()
                .gap(s.of(space::s8()))
                .child(zephium_ui::maker::MakerMark::new(maker).size(s.of(size::icon_m())))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(look::words(
                            format!("{who} starts after this"),
                            text::body(),
                            1,
                            look.ink.primary,
                            s,
                        ))
                        .child(look::words(
                            next.words.clone(),
                            text::small(),
                            2,
                            look.ink.tertiary,
                            s,
                        ))
                        .child(
                            div()
                                .flex()
                                .ml(-space::s8())
                                .pt(s.of(space::s4()))
                                .child(
                                    way("next-now", "Start now").on_press(move |w, cx| now(w, cx)),
                                )
                                .child(
                                    way("next-not", "Don’t start")
                                        .on_press(move |w, cx| not(w, cx)),
                                ),
                        ),
                )
                .into_any_element()
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_inside_another_is_the_same_place() {
        let meet = |a, b| meets(Path::new(a), Path::new(b));
        assert!(meet("/site", "/site"));
        assert!(meet("/site/web", "/site") && meet("/site", "/site/web"));
        assert!(!meet("/site", "/site-two"));
    }
}
