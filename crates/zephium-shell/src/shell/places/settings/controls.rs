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
    skills: Option<(Scope, Result<Vec<String>, ()>)>,
    reading: Option<gpui::Task<()>>,
    site: Option<String>,
    details: Option<String>,
    report: Option<gpui::Task<()>>,
    locating: Option<gpui::Task<()>>,
    notices: Option<std::path::PathBuf>,
}

impl Shell {
    pub(super) fn protection_lists(&self, cx: &Context<Self>) -> Row {
        let lists = *self.store.state.lists;
        let mut row = SettingRow::new("lists", "Protection lists");
        if let Some(lists) = lists {
            let state = match lists.phase {
                Phase::Fresh if !lists.refresh => "Included with Zephium.",
                Phase::Fresh => "Up to date.",
                Phase::Refreshing => "Checking for updates…",
                Phase::Idle => "Waiting to check.",
                Phase::Stale => "An update is due.",
                Phase::Failed(_) => "The last check failed.",
                Phase::Unavailable(_) | Phase::Shutdown => "Lists unavailable.",
            };
            let about = match (lists.count, lists.revision) {
                (Some(n), Some(rev)) => format!("{n} lists · Version {rev} · {state}"),
                _ => state.to_owned(),
            };
            row = row.about(about);
            if lists.refresh && !matches!(lists.phase, Phase::Shutdown | Phase::Refreshing) {
                row = row.control(Button::new("refresh-lists", "Refresh").on_press(act(
                    cx,
                    |this, _, cx| {
                        this.browse(Ask::Site(zephium_host::sites::SiteAsk::RefreshLists), cx);
                    },
                )));
            }
        } else {
            row = row.about("No list information yet.");
        }
        (
            "protection refresh filter lists ads blocking update status".into(),
            row.into_any_element(),
        )
    }

    pub(super) fn access_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = vec![self.memory_row(window, cx)];
        let controls = &self.everyday.settings.controls;
        let mut skills = SettingRow::new("agent-skills", "Skills");
        if controls.reading.is_some() {
            skills = skills.about("Reading skills…");
        } else {
            let scope = self.store.state.canvas.scope;
            let known = controls.skills.as_ref().filter(|(s, _)| *s == scope);
            skills = match known {
                Some((_, Ok(names))) if names.is_empty() => {
                    skills.about("No skills are available here.")
                }
                Some((_, Ok(names))) => {
                    skills.under(div().flex().flex_col().gap(space::s6()).children(
                        names.iter().map(|name| {
                            div()
                                .step(text::body())
                                .text_color(cx.look().ink.secondary)
                                .child(name.clone())
                        }),
                    ))
                }
                Some((_, Err(_))) => {
                    skills.error(Some("Couldn’t read the skills for this workspace."))
                }
                None => skills.about("See which skills the agent can use here."),
            };
            skills = skills.control(
                Button::new(
                    "read-skills",
                    if known.is_some() {
                        "Refresh"
                    } else {
                        "Show skills"
                    },
                )
                .on_press(act(cx, move |this, _, cx| {
                    let query = this.store.link.skills();
                    this.everyday.settings.controls.reading =
                        Some(cx.spawn(async move |this, cx| {
                            let result = query.await.map_err(|_| ());
                            let _ = this.update(cx, |this, cx| {
                                let controls = &mut this.everyday.settings.controls;
                                controls.reading = None;
                                if this.store.state.canvas.scope == scope {
                                    controls.skills = Some((scope, result));
                                }
                                cx.notify();
                            });
                        }));
                    cx.notify();
                })),
            );
        }
        rows.push((
            "skills instructions agent".into(),
            skills.into_any_element(),
        ));
        let input = self.typed(
            "agent-site",
            "example.com",
            String::new(),
            |this, words, cx| {
                this.check_agent_site(&words, cx);
                false
            },
            window,
            cx,
        );
        let about = self
            .everyday
            .settings
            .controls
            .site
            .clone()
            .unwrap_or_else(|| "Check a public home page without visiting it.".into());
        let check = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&input, "Site to check", size::kept() * 1.7))
            .child(
                Button::new("agent-check", "Check site").on_press(act(cx, move |this, _, cx| {
                    this.check_agent_site(&input.read(cx).value(), cx)
                })),
            );
        rows.push((
            "agent site access never allow deny private sensitive domains permissions".into(),
            SettingRow::new("agent-access", "Sites the agent can read")
                .about(about)
                .under(check)
                .into_any_element(),
        ));
        rows
    }

    fn check_agent_site(&mut self, words: &str, cx: &mut Context<Self>) {
        let words = words.trim();
        self.everyday.settings.controls.site = None;
        if words.is_empty() {
            cx.notify();
            return;
        }
        if words.len() > 253 || words.contains(['/', '@', ':', '?', '#', '\\']) {
            self.notice("Write a site like example.com.", cx);
            return;
        }
        if let Some(site) = self.written_site(words, cx)
            && let Ok(url) = url::Url::parse(&format!("https://{site}/"))
        {
            self.everyday.settings.controls.site =
                Some(if zephium_host::cards::runs::public_page(&url) {
                    format!("The agent may try to read the public home page of {site}.")
                } else {
                    format!("The agent can’t read the public home page of {site}.")
                });
        }
        cx.notify();
    }

    fn memory_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Row {
        const PAGE: usize = 6;
        let words = "memory search clear all forget facts remembered".into();
        let mut row = SettingRow::new("memory", "Memory");
        if self.store.state.attention.facts.is_empty() {
            return (
                words,
                row.about("Nothing remembered here yet.").into_any_element(),
            );
        }
        if self.everyday.settings.controls.memory.is_none() {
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
        let Some((input, _)) = &controls.memory else {
            return (words, row.into_any_element());
        };
        let query = input
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(256)
            .collect::<String>()
            .to_lowercase();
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
        let mut list = div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .child(SearchField::field(
                input,
                "Find a memory",
                "",
                size::kept() * 1.9,
            ));
        if count == 0 {
            list = list.child(
                div()
                    .step(text::small())
                    .text_color(cx.look().ink.secondary)
                    .child("No matching memories."),
            );
        }
        for (f, _) in matches.skip(start).take(PAGE) {
            let label = match f.applies {
                AppliesTo::Profile => "Across this profile",
                AppliesTo::Space(_) => "In this space",
                AppliesTo::Workspace(_) => "In this workspace",
            };
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s2())
                    .child(
                        div()
                            .step(text::body())
                            .text_color(cx.look().ink.primary)
                            .child(f.text.clone()),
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
                    steps = steps.child(Button::new(name, name).size(ButtonSize::Small).on_press(
                        act(cx, move |this, _, cx| {
                            this.everyday.settings.controls.offset = offset;
                            cx.notify();
                        }),
                    ));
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
        row = row.about("Memories for this profile, space and workspace.");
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
            "Remove all {count} memories here? Profile memories will disappear from every space. \
             Memories specific to other spaces or workspaces will stay."
        );
        self.confirm_setting(
            window,
            message,
            move |this, cx| {
                this.everyday.settings.clearing_memory = true;
                this.clear_memories(scope, original, 0, cx);
                cx.notify();
            },
            cx,
        )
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
            self.say(Sign::Tick, "Memories removed", None, cx);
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
            self.notice(
                "Memory changed. Check what’s left before clearing again.",
                cx,
            );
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
            row = row.about("Reading local diagnostics…");
        } else {
            row = row
                .about("Version, system and session counts. No page or profile details.")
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
                this.everyday.settings.controls.notices = path;
                this.everyday.settings.controls.locating = None;
                cx.notify();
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
