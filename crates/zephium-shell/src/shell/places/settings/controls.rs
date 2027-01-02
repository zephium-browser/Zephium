use super::super::settings_owned::Row;
use super::*;
use zephium_core::{
    ports::blocker::BlockerCatalogPhase as Phase,
    product::{AppliesTo, Intent, Scope},
};

#[derive(Default)]
pub(super) struct Controls {
    memory: Option<(Entity<InputState>, gpui::Subscription)>,
    offset: usize,
    details: Option<String>,
    report: Option<gpui::Task<()>>,
    locating: Option<gpui::Task<()>>,
    notices: Option<std::path::PathBuf>,
}

impl Shell {
    /// What the blocking works from. Nothing while there is nothing to tell.
    pub(super) fn protection_lists(&self, cx: &Context<Self>) -> Option<Row> {
        let lists = (*self.store.state.lists)?;
        let state = match lists.phase {
            Phase::Fresh if !lists.refresh => "Updated with Zephium.",
            Phase::Fresh => "Up to date.",
            Phase::Refreshing => "Checking for updates…",
            Phase::Idle | Phase::Stale => "Updates automatically.",
            Phase::Failed(_) => "Last update failed. Current lists still work.",
            Phase::Unavailable(_) | Phase::Shutdown => "Couldn’t read the lists. Restart Zephium.",
        };
        let about = match lists.count {
            Some(n) => format!("{n} lists. {state}"),
            None => state.to_owned(),
        };
        let mut row = SettingRow::new("lists", "Filter lists").about(about);
        if lists.refresh && !matches!(lists.phase, Phase::Shutdown | Phase::Refreshing) {
            row = row.control(
                Button::new("refresh-lists", self.tr("Refresh")).on_press(act(
                    cx,
                    |this, _, cx| {
                        this.browse(Ask::Site(zephium_host::sites::SiteAsk::RefreshLists), cx);
                    },
                )),
            );
        }
        Some((
            "protection refresh filter lists ads blocking update status".into(),
            row.into_any_element(),
        ))
    }

    pub(super) fn memory_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Row {
        const PAGE: usize = 8;
        let words = "memory search clear all forget facts remembered".into();
        let mut row = SettingRow::new("memory", "Saved memories");
        if self.store.state.attention.facts.len() < PAGE {
            self.everyday.settings.controls.memory = None;
            self.everyday.settings.controls.offset = 0;
            if self.store.state.attention.facts.is_empty() {
                return (
                    words,
                    row.about("Nothing remembered here yet.").into_any_element(),
                );
            }
        } else if self.everyday.settings.controls.memory.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find a memory"));
            let sub = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.everyday.settings.controls.offset = 0;
                    cx.notify();
                }
            });
            self.everyday.settings.controls.memory = Some((input, sub));
        }
        let controls = &self.everyday.settings.controls;
        let query = controls
            .memory
            .as_ref()
            .map(|(input, _)| {
                input
                    .read(cx)
                    .value()
                    .trim()
                    .chars()
                    .take(256)
                    .collect::<String>()
                    .to_lowercase()
            })
            .unwrap_or_default();
        let facts = &self.store.state.attention.facts;
        let matches = facts.values().filter(|(fact, _)| {
            if query.is_empty() {
                return true;
            }
            let text = fact.text.to_lowercase();
            query
                .split_whitespace()
                .take(12)
                .all(|word| text.contains(word))
        });
        let count = matches.clone().count();
        let start = controls.offset.min(count.saturating_sub(1) / PAGE * PAGE);
        let mut list =
            div()
                .flex()
                .flex_col()
                .gap(space::s12())
                .children(controls.memory.as_ref().map(|(input, _)| {
                    SearchField::field(input, "Find a memory", "", size::kept() * 1.9)
                }));
        if count == 0 {
            list = list.child(
                div()
                    .step(text::small())
                    .text_color(cx.look().ink.secondary)
                    .child("No matching memories."),
            );
        }
        for (index, (f, _)) in matches.skip(start).take(PAGE).enumerate() {
            let id = f.id;
            let label = match f.applies {
                AppliesTo::Profile => "Across this profile",
                AppliesTo::Space(_) => "In this space",
                AppliesTo::Workspace(_) => "In this workspace",
            };
            let handle = window
                .use_keyed_state(("memory-actions", index), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone();
            let focused = handle.contains_focused(window, cx);
            list = list.child(
                div()
                    .track_focus(&handle)
                    .group("memory-row")
                    .flex()
                    .flex_col()
                    .gap(space::s2())
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(space::s8())
                            .child(
                                div()
                                    .step(text::body())
                                    .text_color(cx.look().ink.primary)
                                    .flex_1()
                                    .min_w_0()
                                    .child(f.text.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(space::s8())
                                    .opacity(if focused { 1. } else { 0. })
                                    .group_hover("memory-row", |el| el.opacity(1.))
                                    .child(
                                        Button::new(("correct-memory", index), self.tr("Edit"))
                                            .size(ButtonSize::Small)
                                            .on_press(act(cx, move |this, w, cx| {
                                                this.show_panel(Some(Panel::Knows), cx);
                                                this.correct_fact(id, w, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new(("forget-memory", index), self.tr("Forget"))
                                            .size(ButtonSize::Small)
                                            .on_press(act(cx, move |this, w, cx| {
                                                this.confirm_change(
                                                    w,
                                                    "Forget this memory?".into(),
                                                    this.tr("Forget"),
                                                    move |this, cx| {
                                                        this.browse(
                                                            Ask::Edit(Intent::Forget(id)),
                                                            cx,
                                                        );
                                                    },
                                                    cx,
                                                )
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .step(text::small())
                            .text_color(cx.look().ink.tertiary)
                            .child(label),
                    ),
            );
        }
        if count > PAGE {
            let mut steps = div().flex().items_center().gap(space::s8());
            for (name, offset) in [
                ("Previous", start.checked_sub(PAGE)),
                ("Next", (start + PAGE < count).then_some(start + PAGE)),
            ] {
                if let Some(offset) = offset {
                    steps = steps.child(
                        Button::new(name, self.tr(name))
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.everyday.settings.controls.offset = offset;
                                cx.notify();
                            })),
                    );
                }
            }
            list = list.child(
                steps.child(
                    div()
                        .step(text::small())
                        .text_color(cx.look().ink.secondary)
                        .child(format!(
                            "{}–{} of {count}",
                            start + 1,
                            (start + PAGE).min(count)
                        )),
                ),
            );
        }
        if self.everyday.settings.clearing_memory {
            row = row.about("Clearing memories…");
        } else if query.is_empty() {
            row = row.control(
                Button::new("forget-all", "Clear all…")
                    .on_press(act(cx, |this, w, cx| this.confirm_memories(w, cx))),
            );
        }
        (words, row.under(list).into_any_element())
    }

    fn confirm_memories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scope = self.store.state.canvas.scope;
        let original = self.store.state.attention.clone();
        let count = original.facts.len();
        let message = format!(
            "Clear all {count} memories here? Profile memories are cleared from every space. \
             Those of other spaces or workspaces stay."
        );
        self.confirm_change(
            window,
            message,
            "Clear",
            move |this, cx| {
                this.everyday.settings.clearing_memory = true;
                this.clear_memories(scope, original, 0, cx);
                cx.notify();
            },
            cx,
        )
    }

    /// What was cleared may still lie in a copy from before an upgrade.
    pub(in crate::shell) fn forget_copies(&self, cx: &mut Context<Self>) {
        let gone = self.store.link.forget_copies();
        cx.spawn(async move |this, cx| {
            if !gone.await {
                let _ = this.update(cx, |this, cx| {
                    this.notice(zephium_host::history::COPY_LEFT, cx)
                });
            }
        })
        .detach();
    }

    // Each Forget needs a newly issued revision. Never delete an edit or a
    // new fact that wasn't in the set the person agreed to remove.
    fn clear_memories(
        &mut self,
        scope: Scope,
        original: std::sync::Arc<zephium_host::contract::Attention>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some((id, (next, _))) = original.facts.get_index(index) else {
            self.everyday.settings.clearing_memory = false;
            self.forget_copies(cx);
            self.say(Sign::Tick, "Memories cleared", None, cx);
            return;
        };
        let frame = &self.store.state;
        if frame.canvas.scope != scope
            || frame
                .attention
                .facts
                .get(id)
                .is_none_or(|(fact, _)| fact != next)
        {
            self.everyday.settings.clearing_memory = false;
            self.notice("Memories changed. Check the list and try again.", cx);
            return;
        }
        self.then(Ask::Edit(Intent::Forget(*id)), move |this, done, _, cx| {
            if done.is_some() {
                this.clear_memories(scope, original, index + 1, cx);
            } else {
                this.everyday.settings.clearing_memory = false;
                this.notice("Couldn’t clear all memories. Check what’s left.", cx);
            }
        });
    }

    pub(super) fn diagnostics_row(&self, cx: &Context<Self>) -> Row {
        let controls = &self.everyday.settings.controls;
        let mut row = SettingRow::new("diagnostics", "Diagnostics");
        if let Some(text) = &controls.details {
            let copy = text.clone();
            row = row
                .about(text.clone())
                .control(Button::new("copy-report", "Copy").on_press(act(
                    cx,
                    move |this, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        this.say(Sign::Tick, "Diagnostics copied", None, cx);
                    },
                )));
        } else if controls.report.is_some() {
            row = row.about("Collecting…");
        } else {
            row = row
                .about("For bug reports: version, system and counts. No pages or names.")
                .control(
                    Button::new("show-report", "Read").on_press(act(cx, |this, _, cx| {
                        this.everyday.settings.controls.report =
                            Some(cx.spawn(async move |this, cx| {
                                let report = cx
                                    .background_spawn(async {
                                        zephium_host::diagnostics::summary(env!(
                                            "CARGO_PKG_VERSION"
                                        ))
                                    })
                                    .await;
                                let _ = this.update(cx, |this, cx| {
                                    this.everyday.settings.controls.details = Some(report);
                                    this.everyday.settings.controls.report = None;
                                    cx.notify();
                                });
                            }));
                        cx.notify();
                    })),
                );
        }
        (
            "diagnostics copy system report session logs crashes version".into(),
            row.into_any_element(),
        )
    }

    pub(super) fn licences_row(&self, cx: &Context<Self>) -> Row {
        let mut row = SettingRow::new("licences", "Open source licences")
            .about("Zephium uses the Mozilla Public License 2.0.");
        if let Some(path) = &self.everyday.settings.controls.notices {
            let path = path.clone();
            row = row.control(
                Button::new("licence-file", "Show files")
                    .on_press(act(cx, move |_, _, cx| cx.reveal_path(&path))),
            );
        } else {
            row = row.control(Button::new("licence-link", "Read licence").on_press(act(
                cx,
                |this, w, cx| {
                    this.open_from_place(
                        "https://www.mozilla.org/MPL/2.0/".into(),
                        "Mozilla Public License 2.0".into(),
                        w,
                        cx,
                    )
                },
            )));
        }
        (
            "licences licenses third party software source credits".into(),
            row.into_any_element(),
        )
    }

    pub(in crate::shell::places) fn locate_notices(&mut self, cx: &mut Context<Self>) {
        self.everyday.settings.controls.locating = Some(cx.spawn(async move |this, cx| {
            let path = cx
                .background_spawn(async {
                    let exe = std::env::current_exe().ok()?;
                    let root = exe.parent()?;
                    #[cfg(target_os = "macos")]
                    let root = root.parent()?.join("Resources");
                    let path = root.join("licenses/THIRD_PARTY_NOTICES.txt");
                    path.is_file().then_some(path)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let controls = &mut this.everyday.settings.controls;
                controls.locating = None;
                if controls.notices != path {
                    controls.notices = path;
                    cx.notify();
                }
            });
        }));
    }
}

#[test]
fn clearing_only_removes_memories_present_at_confirmation() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        for (index, text) in ["I take the train", "I like the coast"]
            .into_iter()
            .enumerate()
        {
            b.update(|s, _, _| s.enqueue(Ask::Remember(text.into())))?;
            b.settle(
                |_| true,
                |s| s.store.state.attention.facts.len() == index + 1,
            )?;
        }
        let original = b.read(|s| s.store.state.attention.clone());
        b.update(|s, _, _| s.enqueue(Ask::Remember("I prefer a window seat".into())))?;
        b.settle(|_| true, |s| s.store.state.attention.facts.len() == 3)?;
        b.update(|s, _, cx| {
            s.everyday.settings.clearing_memory = true;
            s.clear_memories(s.store.state.canvas.scope, original, 0, cx);
        })?;
        b.settle(|_| true, |s| !s.everyday.settings.clearing_memory)?;
        let remaining = b.read(|s| s.store.state.attention.clone());
        assert_eq!(remaining.facts.len(), 1);
        assert!(remaining
            .facts
            .values()
            .any(|(fact, _)| fact.text == "I prefer a window seat"));
        Ok(())
    })
}
