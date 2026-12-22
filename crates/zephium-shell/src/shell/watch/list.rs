use super::*;
use crate::shell::places::{bell::moment, words::local_date};
use gpui::prelude::FluentBuilder as _;

const PAGE: usize = 8;

fn state(row: &Watching, wait: Waiting) -> Option<String> {
    if row.remote().is_some_and(|r| r.removing) {
        return Some("Removal pending".into());
    }
    if row.paused {
        return Some("Paused".into());
    }
    if let Some(problem) = &row.last_error {
        return Some(problem.clone());
    }
    if row.plan.as_ref().is_some_and(|p| p.muted) {
        return Some("Similar changes hidden".into());
    }
    Some(match wait {
        Waiting::Battery => "Waiting for power".into(),
        Waiting::Ended => "Ended".into(),
        Waiting::Paused => "Paused".into(),
        Waiting::Offline => "Offline · will retry".into(),
        Waiting::Disabled => "Work is off".into(),
        Waiting::Retry(t) => format!("Trying again {}", when(t)),
        _ => return None,
    })
}

fn bare(id: impl Into<gpui::ElementId>, label: &'static str) -> Button {
    Button::new(id, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}
fn icon(id: impl Into<gpui::ElementId>, sign: Sign, label: &'static str) -> Button {
    Button::icon(id, sign, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}
fn pointing(id: impl Into<gpui::ElementId>, show: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .when(!show, |el| {
            el.opacity(0.).group_hover("watch-row", |el| el.opacity(1.))
        })
}
fn line(name: String, cx: &Context<Shell>) -> gpui::Stateful<gpui::Div> {
    let look = zephium_ui::tokens::ActiveLook::look(&**cx);
    div()
        .id(SharedString::from(name))
        .group("watch-row")
        .flex()
        .flex_none()
        .items_center()
        .px(space::s12())
        .gap(space::s8() + space::s2())
        .rounded(radius::row())
        .min_h(size::table_row())
        .hover(|el| el.bg(look.fill.quiet))
        .text_color(look.ink.primary)
}

impl Shell {
    fn watch_name(&self, row: &Watching) -> String {
        let task = self
            .store
            .state
            .attention
            .tasks
            .get(&row.key.task)
            .map(|(task, _)| task.title.as_str());
        let Some(plan) = &row.plan else {
            return task.unwrap_or("Watch").to_owned();
        };
        let o = &plan.options;
        let name = self
            .card(o.card)
            .filter(|_| self.card_url(o.card).as_deref() == Some(o.at.url.as_str()))
            .map(|c| c.title.as_str())
            .filter(|t| !t.is_empty())
            .or_else(|| {
                task.map(|s| {
                    s.strip_prefix("Price of ")
                        .or_else(|| s.strip_prefix("Watching "))
                        .unwrap_or(s)
                })
            });
        let Some(name) = name.filter(|s| !s.is_empty() && !s.contains("://")) else {
            return site(&o.at.url);
        };
        let title = match name.rsplit_once(" · ") {
            Some((head, tail)) if tail.starts_with(['$', '€', '£']) => head,
            _ => name,
        };
        answer::short(title, 80)
    }
    pub(in crate::shell) fn finding_words(
        &self,
        row: &Watching,
        f: &Finding,
    ) -> (String, String, String) {
        let name = self.watch_name(row);
        let source = row
            .plan
            .as_ref()
            .map(|p| site(&p.options.at.url))
            .unwrap_or_default();
        let price = row
            .plan
            .as_ref()
            .is_some_and(|p| matches!(Rule::parse(&p.options.words), Some(Rule::Price(..))));
        let change = if price {
            format!("is {}", value(&f.after))
        } else {
            format!("· {}", f.after)
        };
        let at = moment(f.at, self.today()).unwrap_or_default();
        let old = f
            .before
            .as_deref()
            .map(|v| format!(" · was {}", answer::short(&value(v), 48)))
            .unwrap_or_default();
        (
            name,
            answer::short(&change, 96),
            format!("{at}{old} · {source}"),
        )
    }

    fn sorted_findings(&self, seen: bool) -> Vec<(&Watching, &Finding)> {
        let mut rows: Vec<_> = self
            .connected
            .watch
            .rows
            .iter()
            .flat_map(|(r, _)| {
                r.plan.iter().flat_map(move |p| {
                    p.findings
                        .iter()
                        .filter(move |f| f.seen == seen)
                        .map(move |f| (r, f))
                })
            })
            .collect();
        rows.sort_by_key(|(_, f)| std::cmp::Reverse(f.at));
        rows
    }
    pub(in crate::shell) fn findings(&self) -> Vec<(&Watching, &Finding)> {
        self.sorted_findings(false)
    }

    fn watching_row(
        &self,
        row: &Watching,
        wait: Waiting,
        wide: Pixels,
        show: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = zephium_ui::tokens::ActiveLook::look(&**cx);
        let key = row.key;
        let id = |part: &str| SharedString::from(format!("{}-{part}", key.task));
        let row_el = line(key.task.to_string(), cx);
        if self.connected.watch.removing == Some(key) {
            return row_el
                .flex_wrap()
                .py(space::s8())
                .step(text::body())
                .child("Remove this watch and all its findings?")
                .child(div().flex_1())
                .child(
                    bare(id("keep"), "Keep").on_press(self.on_shell(cx, |s, _, cx| {
                        s.connected.watch.removing = None;
                        cx.notify();
                    })),
                )
                .child(
                    bare(id("remove"), "Remove watch")
                        .kind(ButtonKind::Danger)
                        .on_press(
                            self.on_shell(cx, move |s, _, _| s.change_watch(WatchAsk::Stop(key))),
                        ),
                )
                .into_any_element();
        }
        let title = self.watch_name(row);
        let condition = row.plan.as_ref().map(|p| {
            let words = &p.options.words;
            words
                .strip_prefix("this is ")
                .or_else(|| words.strip_prefix("this "))
                .unwrap_or(words)
                .to_owned()
        });
        let issue = state(row, wait);
        let narrow = wide < size::ask() + size::menu_choices();
        let text = div()
            .flex()
            .flex_1()
            .min_w_0()
            .when(narrow, |el| el.flex_col())
            .when(!narrow, |el| el.items_center().gap(space::s8()))
            .child(
                div()
                    .step(text::body())
                    .one_line()
                    .min_w_0()
                    .when(!narrow, |el| el.max_w(wide / 3.))
                    .child(title),
            )
            .children(condition.map(|words| {
                div()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(words)
            }));
        let body = row_el
            .py(space::s6())
            .children(row.plan.as_ref().map(|p| self.watch_icon(&p.options, cx)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(text)
                    .children(issue.map(|problem| {
                        div()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child(problem)
                    })),
            );
        if row.remote().is_some_and(|r| r.removing) {
            return body.into_any_element();
        }
        let paused = row.paused;
        let pause = if paused { "Resume" } else { "Pause" };
        let sign = if paused { Sign::Play } else { Sign::Pause };
        let toggle = || {
            self.on_shell(cx, move |s, _, _| {
                s.change_watch(WatchAsk::Pause(key, !paused))
            })
        };
        let change = || {
            self.on_shell(cx, move |s, w, cx| {
                if let Some(o) = s
                    .connected
                    .watch
                    .rows
                    .iter()
                    .find(|(r, _)| r.key == key)
                    .and_then(|(r, _)| r.plan.as_ref())
                    .map(|p| p.options.clone())
                {
                    s.watch_sheet(o, Some(key), w, cx);
                }
            })
        };
        let mut items = vec![MenuItem::new(id("toggle"), pause)
            .sign(sign)
            .on_press(toggle())];
        if row.plan.is_some() {
            items.push(
                MenuItem::new(id("edit"), "Change…")
                    .sign(Sign::Rename)
                    .on_press(change()),
            );
        }
        items.push(
            MenuItem::new(id("stop"), "Remove…")
                .sign(Sign::Delete)
                .danger()
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    s.connected.watch.removing = Some(key);
                    cx.notify();
                })),
        );
        let more = id("more");
        let menu = Menu::new(id("options"), size::menu_choices()).group(items);
        body.children((!narrow).then(|| {
            pointing(id("actions"), show)
                .child(icon(id("pause"), sign, pause).on_press(toggle()))
                .children(
                    row.plan
                        .is_some()
                        .then(|| icon(id("change"), Sign::Rename, "Change").on_press(change())),
                )
        }))
        .children(row.last_value().map(|v| {
            div()
                .max_w(wide / 4.)
                .one_line()
                .step(text::label())
                .child(answer::short(&value(&v.value), 64))
        }))
        .child(
            Opens::new(
                id("menu"),
                move |open, press| {
                    icon(more, Sign::More, "Watch actions")
                        .on(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(menu),
            )
            .anchor(gpui::Anchor::TopRight),
        )
        .into_any_element()
    }

    fn watch_pages(
        &self,
        findings: bool,
        page: usize,
        count: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if count <= PAGE {
            return None;
        }
        let go = |label: &'static str, to| {
            bare(SharedString::from(format!("{label}-{findings}")), label).on_press(self.on_shell(
                cx,
                move |s, _, cx| {
                    let watch = &mut s.connected.watch;
                    if findings {
                        watch.findings_page = to
                    } else {
                        watch.page = to
                    }
                    cx.notify();
                },
            ))
        };
        Some(
            div()
                .flex()
                .justify_end()
                .children((page > 0).then(|| go("Previous", page - 1)))
                .children(((page + 1) * PAGE < count).then(|| go("Next", page + 1)))
                .into_any_element(),
        )
    }

    /// The pages it keeps an eye on, and what was already looked at.
    pub(in crate::shell) fn watching(
        &self,
        wide: Pixels,
        show: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let watches = &self.connected.watch;
        let mut list = div().flex().flex_col().flex_none().w_full();
        let count = watches.rows.len();
        let page = watches.page.min(count.saturating_sub(1) / PAGE);
        for (row, wait) in watches.rows.iter().skip(page * PAGE).take(PAGE) {
            list = list.child(self.watching_row(row, *wait, wide, show, cx));
        }
        list = list.children(self.watch_pages(false, page, count, cx));
        let seen = self.sorted_findings(true);
        if seen.is_empty() {
            return list.into_any_element();
        }
        let open = watches.archive;
        list = list.child(
            GroupHead::new("seen-findings", "Seen before", seen.len()).folds(
                open,
                self.on_shell(cx, |s, _, cx| {
                    let watches = &mut s.connected.watch;
                    watches.archive = !watches.archive;
                    watches.findings_page = 0;
                    cx.notify();
                }),
            ),
        );
        if open {
            let page = watches
                .findings_page
                .min(seen.len().saturating_sub(1) / PAGE);
            for (row, f) in seen.iter().skip(page * PAGE).take(PAGE) {
                let (title, change, detail) = self.finding_words(row, f);
                let (key, id) = (row.key, f.id.clone());
                let name = SharedString::from(format!("seen-{}-{id}", key.task));
                let open = self.on_shell(cx, move |s, w, cx| s.read_finding(key, &id, true, w, cx));
                list = list.child(
                    TellRow::new(name, format!("{title} {change}"))
                        .about(detail)
                        .on_press(open),
                );
            }
            list = list.children(self.watch_pages(true, page, seen.len(), cx));
        }
        list.into_any_element()
    }
}

impl Shell {
    pub(in crate::shell) fn calendar_findings(
        &self,
        first: zephium_core::tasks::Date,
        days: i32,
    ) -> Vec<zephium_core::product::Event> {
        self.sorted_findings(false)
            .into_iter()
            .chain(self.sorted_findings(true))
            .filter_map(|(r, f)| {
                let time = jiff::Timestamp::from_millisecond(f.at)
                    .ok()?
                    .to_zoned(jiff::tz::TimeZone::system());
                let date = local_date(&time)?;
                if date < first || date >= first.add_days(days)? {
                    return None;
                }
                let (name, change, _) = self.finding_words(r, f);
                Some(zephium_core::product::Event {
                    date,
                    minute: time.hour() as u16 * 60 + time.minute() as u16,
                    title: format!("{name} {change}"),
                    minutes: None,
                })
            })
            .take(256)
            .collect()
    }
}
