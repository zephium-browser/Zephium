use super::*;
use gpui::StyledImage;
use zephium_ui::parts::Typed as _;

const PAGE: usize = 8;
fn source(row: &Watching) -> String {
    let Some(plan) = &row.plan else {
        return "Watch".into();
    };
    url::Url::parse(&plan.options.at.url)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_default()
}
fn state(row: &Watching, wait: Waiting) -> String {
    if let Some(r) = row.remote() {
        if r.removing {
            return "Removal pending".into();
        }
        if r.dirty {
            return "Waiting to sync".into();
        }
    }
    match wait {
        Waiting::Battery => "Waiting for power".into(),
        Waiting::Ended => "Ended".into(),
        Waiting::Paused => "Paused".into(),
        Waiting::Offline => "Offline · will retry".into(),
        Waiting::Disabled => "Work is off".into(),
        Waiting::Looking if row.remote().is_some() => "Syncing".into(),
        Waiting::Looking => "Checking".into(),
        Waiting::Due => "Due".into(),
        Waiting::Until(t) | Waiting::Retry(t) => format!(
            "Next {}",
            when(row.remote().and_then(|r| r.next).unwrap_or(t))
        ),
    }
}

impl Shell {
    pub(in crate::shell) fn findings(&self) -> Vec<(&Watching, &Finding)> {
        let mut rows: Vec<_> = self
            .connected
            .watch
            .rows
            .iter()
            .flat_map(|(r, _)| {
                r.plan
                    .iter()
                    .flat_map(move |p| p.findings.iter().filter(|f| !f.seen).map(move |f| (r, f)))
            })
            .collect();
        rows.sort_by_key(|(_, f)| std::cmp::Reverse(f.at));
        rows
    }
    fn watch_action(
        &self,
        key: &str,
        label: &'static str,
        ask: WatchAsk,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(SharedString::from(format!("{key}-{label}")), label)
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |s, _, _| {
                s.connected.watch.removing = None;
                let made = matches!(ask, WatchAsk::MakeTask(..));
                s.then(m::Ask::Watch(ask.clone()), move |s, done, _, cx| {
                    if made && done.is_some() {
                        s.notice("Added to Tasks", cx);
                    }
                    s.load_watches(cx);
                });
            }))
    }
    fn watch_page(&self, label: &'static str, page: usize, cx: &Context<Self>) -> Button {
        Button::new(label, label)
            .kind(ButtonKind::Bare)
            .on_press(self.on_shell(cx, move |s, _, cx| {
                s.connected.watch.page = page;
                cx.notify();
            }))
    }
    pub(in crate::shell) fn watch_list(
        &self,
        wide: Pixels,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let watches = &self.connected.watch;
        if watches.rows.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col().gap(space::s8());
        let mut hits = self.findings();
        if watches.archive {
            hits.extend(watches.rows.iter().flat_map(|(r, _)| {
                r.plan.iter().flat_map(move |p| {
                    p.findings
                        .iter()
                        .filter(|f| f.seen)
                        .rev()
                        .map(move |f| (r, f))
                })
            }));
        }
        let count = hits.len() + watches.rows.len();
        let page = watches.page.min(count.saturating_sub(1) / PAGE);
        let start = page * PAGE;
        for (row, f) in hits.iter().skip(start).take(PAGE) {
            let Some(plan) = &row.plan else { continue };
            let id = plan.options.card;
            let key = row.key;
            let words = f.after.clone();
            let url = plan.options.at.url.clone();
            let workspace = row.scope.workspace;
            let picture = self.board.borrow().media.picture(id);
            let mut card = Ask::new(
                SharedString::from(format!("hit-{}", f.id)),
                Sign::Show,
                answer::short(&f.after, 200),
            )
            .flat()
            .over(format!("{} · {}", source(row), when(f.at)))
            .fact(
                "Before",
                f.before
                    .clone()
                    .unwrap_or_else(|| "No previous value".into()),
            )
            .fact("Now", f.after.clone());
            if let Some(image) = picture {
                card = card.inside(
                    gpui::img(image)
                        .w(wide - space::s24() * 2.)
                        .h(size::ask() / 3.)
                        .object_fit(gpui::ObjectFit::Contain),
                );
            }
            let mut actions = div()
                .flex()
                .flex_wrap()
                .gap(space::s6())
                .child(
                    Button::new(SharedString::from(format!("open-{}", f.id)), "Open page")
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |s, w, cx| {
                            if let Some(ws) = workspace
                                && Some(ws) != s.workspace()
                            {
                                let target = url.clone();
                                let quote = words.clone();
                                s.leave_workspace(w, cx);
                                s.then(m::Ask::Enter(ws), move |s, done, w, cx| {
                                    s.switched(done, w, cx);
                                    if s.workspace() == Some(ws) {
                                        s.open_finding(id, target, quote, w, cx);
                                    }
                                })
                            } else {
                                s.open_finding(id, url.clone(), words.clone(), w, cx);
                            }
                        })),
                )
                .children(f.task.is_none().then(|| {
                    self.watch_action(
                        &f.id,
                        "Make task",
                        WatchAsk::MakeTask(key, f.id.clone()),
                        cx,
                    )
                }));
            if !f.seen {
                actions = actions
                    .child(
                        self.watch_action(
                            &f.id,
                            "Less like this",
                            WatchAsk::Seen(key, f.id.clone(), true),
                            cx,
                        )
                        .kind(ButtonKind::Bare),
                    )
                    .child(self.watch_action(
                        &f.id,
                        "Seen",
                        WatchAsk::Seen(key, f.id.clone(), false),
                        cx,
                    ));
            }
            list = list.child(card.inside(actions));
        }
        let label = if watches.archive {
            "Hide seen findings"
        } else {
            "Show seen findings"
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .step(text::small())
                        .text_color(zephium_ui::tokens::ActiveLook::look(&**cx).ink.secondary)
                        .child(format!("Watching · {}", watches.rows.len())),
                )
                .child(
                    Button::new("past-findings", label)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, |s, _, cx| {
                            let watches = &mut s.connected.watch;
                            watches.archive = !watches.archive;
                            watches.page = 0;
                            cx.notify();
                        })),
                ),
        );
        for (row, wait) in watches
            .rows
            .iter()
            .skip(start.saturating_sub(hits.len()))
            .take((start + PAGE).saturating_sub(hits.len()).min(PAGE))
        {
            let key = row.key;
            let name = key.task.to_string();
            let removing = watches.removing == Some(key);
            let title = if removing {
                "Remove this watch and all its findings?".to_string()
            } else if let Some(p) = &row.plan {
                format!("{} · {}", source(row), p.options.words)
            } else {
                self.store
                    .state
                    .attention
                    .tasks
                    .get(&key.task)
                    .map_or_else(|| "Watch".into(), |(t, _)| t.title.clone())
            };
            let location = if row.remote().is_some() {
                "Cloud"
            } else if row.signed_in {
                "Signed in here"
            } else {
                "Here"
            };
            let last = row
                .last_look_ms
                .map_or("No checks yet".to_owned(), |t| format!("Last {}", when(t)));
            let detail = format!("{location} · {last} · {}", state(row, *wait));
            let mut card = Ask::new(SharedString::from(name.clone()), Sign::Clock, title)
                .flat()
                .means(detail);
            if row.plan.as_ref().is_some_and(|p| p.muted) {
                card = card.fact(
                    "Quiet",
                    "Similar changes hidden until you change the condition.",
                );
            }
            if let Some(error) = &row.last_error {
                card = card.tone(Tone::Wait).fact("Waiting", error.clone());
            }
            if let Some(sample) = row.last_value() {
                card = card.fact("Last value", answer::short(&sample.value, 96));
            }
            if row.remote().is_some_and(|r| r.removing) {
                list = list.child(card);
                continue;
            }
            let mut controls = div().flex().flex_wrap().gap(space::s6());
            if removing {
                controls = controls.child(
                    self.watch_action(&name, "Remove watch", WatchAsk::Stop(key), cx)
                        .kind(ButtonKind::Danger),
                );
            } else {
                controls = controls.child(self.watch_action(
                    &name,
                    if row.paused { "Resume" } else { "Pause" },
                    WatchAsk::Pause(key, !row.paused),
                    cx,
                ));
                if let Some(plan) = &row.plan {
                    let options = plan.options.clone();
                    controls = controls.child(
                        Button::new(SharedString::from(format!("edit-{name}")), "Change")
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, w, cx| {
                                s.watch_sheet(options.clone(), Some(key), w, cx)
                            })),
                    );
                }
            }
            list = list.child(
                card.inside(
                    controls.child(
                        Button::new(
                            SharedString::from(format!("remove-{name}")),
                            if removing { "Keep" } else { "Remove…" },
                        )
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .on_press(self.on_shell(cx, move |s, _, cx| {
                            s.connected.watch.removing = (!removing).then_some(key);
                            cx.notify();
                        })),
                    ),
                ),
            );
        }
        if page > 0 {
            list = list.child(self.watch_page("Previous", page - 1, cx));
        }
        if start + PAGE < count {
            list = list.child(self.watch_page("Next", page + 1, cx));
        }
        Some(list.into_any_element())
    }
    fn open_finding(
        &mut self,
        id: CardId,
        url: String,
        quote: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(None, cx);
        let quote = quote
            .split_once(' ')
            .and_then(|(n, c)| {
                if !n.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                    return None;
                }
                let sign = match c {
                    "USD" => "$",
                    "EUR" => "€",
                    "GBP" => "£",
                    _ => return None,
                };
                Some(format!("{sign}{n}"))
            })
            .unwrap_or(quote);
        if self.card_url(id).as_ref() == Some(&url)
            && matches!(self.card(id).map(|c| &c.kind), Some(CardKind::Page(_)))
        {
            self.open_card(id, w, cx);
            self.connected.watch.spot = Some((id, url, quote));
            self.find_watch(cx);
        } else {
            self.then(
                m::Ask::Edit(Intent::Open {
                    content: Open::Page {
                        url: url.clone(),
                        title: String::new(),
                    },
                    origin: Origin::Field,
                }),
                move |s, done, w, cx| {
                    if let Some(id) = done.as_ref().and_then(|d| d.card) {
                        s.connected.watch.spot = Some((id, url, quote));
                    }
                    s.page_saved(Origin::Field, None, done, w, cx)
                },
            );
        }
    }
    pub(in crate::shell) fn find_watch(&mut self, cx: &mut Context<Self>) {
        if let Some((id, url, _)) = &self.connected.watch.spot
            && self.open_page_id() == Some(*id)
            && self.front.tools.presented
            && self.front.card == Some(*id)
            && self.card_url(*id).as_ref() == Some(url)
            && let Some((_, _, quote)) = self.connected.watch.spot.take()
        {
            self.ask_page(
                page::PageAsk::Passage {
                    quote,
                    scroll: true,
                    epoch: self.front.tools.epoch,
                },
                cx,
            );
        }
    }
}
