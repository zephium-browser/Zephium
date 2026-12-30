//! Attention changes at the same boundaries as the front page. The only
//! timer belongs to a running focus round, and sleeps until a visible change.
use super::hands::At;
use super::{Panel, ResourceId, Shell, WorkspaceId};
use gpui::{AppContext as _, Context, Task, Window};
use std::time::Instant;
use zephium_core::{ids::CardId, time::*};
use zephium_host::product::Clock;
mod draw;
mod focus;

#[derive(PartialEq)]
struct Front {
    policy: (bool, u16),
    active: bool,
    workspace: WorkspaceId,
    card: Option<CardId>,
    navigation: Option<u64>,
    failed: bool,
}
#[derive(Default)]
pub(super) struct Hours {
    observed: Option<Front>,
    previous: i32,
    site: Option<String>,
    confirm_clear: bool,
    week: bool,
    selected: Option<u32>,
    pinned: Option<u32>,
    /// The bars are one stop for the keys, and the arrows go bar by bar.
    bars: std::cell::OnceCell<gpui::FocusHandle>,
    detail: Option<Overview>,
    /// Where the time went is shown, in place of the hours.
    report: bool,
    /// The circle is out, or away, other than it is by itself.
    dial: Option<bool>,
    high: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    /// What the person chose to focus on: a task, or the workspace.
    on: Option<Option<ResourceId>>,
    /// The sites that stay shut are listed.
    sites: bool,
    site_line: Option<super::Line>,

    data: Overview,
    options_loaded: bool,
    loaded: bool,
    failed: bool,
    read: Option<Task<()>>,
    writes: std::collections::BTreeMap<u64, Task<()>>,
    sequence: u64,
    pending: Option<(u16, Option<ResourceId>)>,
    minutes: Option<u16>,
    running: Option<Running>,
    /// What the last round was on, until something is done about it.
    over: Option<Over>,
    wake: Option<Task<()>>,
}
impl Hours {
    /// What was read may be old by now.
    pub(super) fn refresh(&mut self) {
        self.read = None;
        self.loaded = false;
    }

    pub(super) fn show_report(&mut self, on: bool) {
        self.report = on;
    }
    /// The card shows the circle, which was asked for.
    pub(super) fn dial_out(&self) -> bool {
        self.dial == Some(true)
    }
    pub(super) fn fold_dial(&mut self) {
        self.dial = None;
    }
    pub(super) fn leave_report(&mut self) -> bool {
        std::mem::take(&mut self.report)
    }
    /// The round that runs, as it lies on the day.
    pub(super) fn under_way(
        &self,
        today: zephium_core::product::Date,
    ) -> Option<zephium_core::product::Event> {
        let r = self.running.as_ref()?;
        if r.session.phase != FocusPhase::Focus {
            return None;
        }
        let began = (r.session.phase_started_ms + r.paused_ms) / 60_000;
        (began.div_euclid(24 * 60) == i64::from(today.epoch_days())).then(|| {
            zephium_core::product::Event {
                date: today,
                minute: began.rem_euclid(24 * 60) as u16,
                title: r.name.clone(),
                minutes: Some(r.session.plan.minutes.into()),
            }
        })
    }
    pub(super) fn reopen(&mut self, returning: bool) {
        self.read = None;
        self.loaded = false;
        self.confirm_clear = false;
        if !returning {
            self.pinned = None;
        }
        self.selected = self.pinned;
        self.detail = None;
    }
}
/// A workspace made for a day has no name but its date.
pub(super) fn day_named(name: &str) -> Option<zephium_core::product::Date> {
    let day: jiff::civil::Date = name.parse().ok()?;
    (day.to_string() == name).then(|| {
        zephium_core::product::Date::new(day.year() as u16, day.month() as u8, day.day() as u8)
    })?
}
/// A round that ran to its end.
#[derive(Clone)]
struct Over {
    task: Option<ResourceId>,
    name: String,
    minutes: i64,
}
struct Running {
    session: FocusSession,
    since: Instant,
    paused: Option<Instant>,
    paused_ms: i64,
    workspace: WorkspaceId,
    task: Option<ResourceId>,
    name: String,
    clear: Option<Box<dyn FnOnce()>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        if let Some(clear) = self.clear.take() {
            clear()
        }
    }
}
impl Running {
    fn now(&self) -> i64 {
        self.session.started_ms
            + self
                .paused
                .unwrap_or_else(Instant::now)
                .duration_since(self.since)
                .as_millis() as i64
    }
}
fn wall() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
fn local() -> i64 {
    let z = jiff::Zoned::now();
    z.timestamp().as_millisecond() + i64::from(z.offset().seconds()) * 1000
}

impl Shell {
    fn time_policy(&self) -> (bool, u16) {
        use zephium_core::preferences::{Preference as P, PreferenceValue as V};
        let settings = &self.store.state.settings.value;
        (
            settings.value(P::Track) == V::Switch(true),
            match settings.value(P::Retention) {
                V::Number(n) => n,
                _ => 90,
            },
        )
    }
    pub(in crate::shell) fn account_time(&mut self, w: &Window) {
        if self.store.link.private {
            return;
        }
        let show = self.places.open.is_none();
        let card = self.front_card().filter(|_| show);
        let page = card.and_then(|id| self.store.state.pages.cards.get(&id));
        // With it in the card the person is still on the page.
        let away = self.places.open == Some(Panel::Time);
        let active = w.is_window_active() && w.is_visible() && !away;
        let key = Front {
            policy: self.time_policy(),
            active,
            workspace: self.store.state.canvas.workspace.id,
            card,
            navigation: page.and_then(|p| p.navigation.map(|n| n.into_raw())),
            failed: page.is_some_and(|p| p.failed),
        };
        if self.places.hours.observed.as_ref() != Some(&key)
            && self.store.link.attend(active, card).is_ok()
        {
            self.places.hours.observed = Some(key);
        }
    }

    /// The hours, or where the time went.
    pub fn show_time_spent(&mut self, on: bool, cx: &mut Context<Self>) {
        self.places.hours.report = on;
        // It has gone on since it was read.
        self.places.hours.loaded &= !on;
        cx.notify();
    }

    pub fn present_time(&mut self, mut data: Overview, cx: &mut Context<Self>) {
        let today = self.today();
        for (name, _) in &mut data.workspaces {
            if let Some(day) = day_named(name) {
                *name = super::words::say_day(day, today)
            }
        }
        let h = &mut self.places.hours;
        h.loaded = true;
        h.options_loaded = true;
        if h.selected.is_some() {
            h.detail = Some(data)
        } else {
            h.week = data.report.buckets.len() == 7;
            h.data = data;
        }
        cx.notify();
    }
    fn hours_query(&mut self, cx: &mut Context<Self>) {
        let offset = i64::from((self.today().weekday() + 7 - super::week_start()) % 7);
        let h = &mut self.places.hours;
        let today = local().div_euclid(24 * HOUR_MS) * 24
            - i64::from(h.previous) * if h.week { 168 } else { 24 };
        let q = TimeQuery {
            from_hour: if h.week { today - offset * 24 } else { today },
            bucket_hours: if h.week { 24 } else { 1 },
            buckets: if h.week { 7 } else { 24 },
            site: h.site.clone(),
        };
        let selected = h.selected;
        let week = h.week;
        h.loaded = false;
        h.failed = false;
        let scope = self.store.scope().0;
        h.read = Some(cx.spawn(async move |weak, cx| {
            let result = super::load(&weak, cx, scope, |link| {
                link.clock(Clock::Report(q.clone(), selected))
            })
            .await;
            let _ = weak.update(cx, |s, cx| {
                let same = s.store.scope().0 == scope;
                let h = &mut s.places.hours;
                h.read = None;
                if !same || selected != h.selected || week != h.week {
                    h.pending = None;
                    return cx.notify();
                }
                h.loaded = true;
                let pending = h.pending.take();
                match result {
                    Ok(mut data) => {
                        if h.options_loaded {
                            data.options = h.data.options.clone();
                        }
                        s.present_time(data, cx);
                        if same && let Some((n, task)) = pending {
                            s.start_focus(n, task, cx)
                        }
                    }
                    Err(_) => {
                        h.failed = true;
                        if pending.is_some() {
                            s.notice("Couldn’t load focus settings", cx)
                        }
                    }
                }
                cx.notify()
            });
        }));
    }
    fn begin_round(&mut self, cx: &mut Context<Self>) {
        let minutes = self.focus_minutes();
        let task = self.focus_on().0;
        // What is left says the line from here on.
        self.places.hours.dial = None;
        self.start_focus(minutes, task, cx)
    }
    fn choose_hour(&mut self, i: Option<u32>, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        if h.selected == i {
            return;
        }
        h.selected = i;
        if i.is_some() {
            self.hours_query(cx)
        } else {
            h.detail = None;
            h.read = None;
            h.loaded = true;
            h.failed = false;
        }
        cx.notify()
    }
    fn save_clock(&mut self, call: Clock, cx: &mut Context<Self>) {
        let clear = matches!(call, Clock::Clear);
        let finished = matches!(call, Clock::Finished(_));
        let write = self.store.link.clock(call);
        let h = &mut self.places.hours;
        h.sequence += 1;
        let key = h.sequence;
        h.writes.insert(
            key,
            cx.spawn(async move |weak, cx| {
                let failed = write.await.is_err();
                let _ = weak.update(cx, |s, cx| {
                    s.places.hours.writes.remove(&key);
                    if failed {
                        s.places.hours.options_loaded = false;
                        s.notice("Couldn’t save Time changes", cx)
                    } else if clear {
                        s.places.hours.observed = None;
                        s.places.hours.data.report = Default::default();
                        s.places.hours.reopen(false);
                        s.hours_query(cx);
                        cx.notify()
                    } else if finished {
                        if s.places.open == Some(Panel::Time) {
                            s.hours_query(cx)
                        }
                        s.refresh_calendar(cx);
                    }
                });
            }),
        );
    }
    fn change_options(&mut self, change: impl FnOnce(&mut FocusOptions), cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        let mut options = h.data.options.clone();
        change(&mut options);
        if !options.valid() {
            return self.notice("Remove a site before adding another", cx);
        }
        h.data.options = options.clone();
        self.save_clock(Clock::Options(options), cx);
        self.apply_gate();
        cx.notify()
    }
    fn shut_line(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<super::InputState> {
        use zephium_ui::parts::inline::{InputEvent, InputState};
        if let Some((line, _)) = &self.places.hours.site_line {
            return line.clone();
        }
        let line = cx.new(|cx| InputState::new(w, cx).placeholder("Add a site, like news.com"));
        let sub = cx.subscribe_in(&line, w, |s, line, e: &InputEvent, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                let Some(site) = normalize_site(&line.read(cx).value()) else {
                    return s.notice("Write the address of a site", cx);
                };
                s.change_options(
                    |o| {
                        if !o.shut.contains(&site) {
                            o.shut.push(site)
                        }
                    },
                    cx,
                );
                line.update(cx, |line, cx| line.set_value("", w, cx));
            }
        });
        self.places.hours.site_line = Some((line.clone(), sub));
        line
    }
    pub(in crate::shell) fn focus_minutes(&self) -> u16 {
        self.places.hours.minutes.unwrap_or_else(|| {
            // To the end of what it is planned for, while that is a round.
            let left = self.block_ends().filter(|_| self.places.hours.on.is_none());
            let left = left.map(|ends| ends.saturating_sub(self.minute_now()));
            left.filter(|left| (10..=90).contains(left)).unwrap_or(25)
        })
    }

    pub fn start_focus(&mut self, minutes: u16, task: Option<ResourceId>, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("Focus is available outside private windows", cx);
        }
        let task_name = task.and_then(|id| self.title_of(id)).map(String::from);
        let h = &mut self.places.hours;
        if h.running.is_some() {
            return self.bring(Panel::Time, cx);
        }
        if !h.options_loaded {
            h.pending = Some((minutes, task));
            return self.hours_query(cx);
        }
        let plan = FocusPlan {
            minutes,
            breaks: h.data.options.breaks,
        };
        if !plan.valid() {
            return;
        }
        let workspace = &self.store.state.canvas.workspace;
        let name = if task.is_some() {
            task_name.unwrap_or_else(|| "Task".into())
        } else if workspace.name.is_empty() || day_named(&workspace.name).is_some() {
            "Focus".into()
        } else {
            workspace.name.clone()
        };
        h.over = None;
        h.running = Some(Running {
            since: Instant::now(),
            paused: None,
            paused_ms: 0,
            session: FocusSession::start(plan, local()),
            workspace: workspace.id,
            task,
            name,
            clear: self.pages.borrow().clear_focus_on_close(),
        });
        self.advance_focus(cx)
    }
    fn apply_gate(&self) {
        let h = &self.places.hours;
        let Some(r) = &h.running else { return };
        let now = r.now();
        if r.paused.is_some() {
            return self.pages.borrow().focus_gate(None);
        }
        let mut gate = r.session.gate(&h.data.options.shut, now);
        if let Some(gate) = &mut gate {
            let delta = wall() - now;
            for (_, until) in &mut gate.allowed {
                *until += delta
            }
        }
        self.pages.borrow().focus_gate(gate);
    }
    fn advance_focus(&mut self, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        let Some(r) = &mut h.running else { return };
        let now = r.now();
        let mut completed = vec![];
        while now >= r.session.phase_ends_ms {
            let end = r.session.phase_ends_ms;
            if r.session.phase == FocusPhase::Focus {
                let started = r.session.phase_started_ms;
                h.data.focused_today += end - started;
                completed.push(Round {
                    // Attribute the round to its actual finish day. Only
                    // minutes spent in focus count toward the goal.
                    started: started + r.paused_ms,
                    ended: end + r.paused_ms,
                    workspace: Some(r.workspace),
                    task: r.task,
                });
            }
            if r.session.advance(end).1.is_some() {
                h.over = Some(Over {
                    task: r.task,
                    name: r.name.clone(),
                    minutes: r.session.plan.minutes.into(),
                });
                h.running = None;
                break;
            }
        }
        if let Some(r) = &mut h.running {
            r.session.advance(now);
            let delay = r.session.next_wake(now);
            h.wake = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(delay).await;
                let _ = weak.update(cx, |s, cx| s.advance_focus(cx));
            }));
            self.apply_gate();
        }
        if self.places.hours.running.is_none() && self.places.hours.over.is_some() {
            self.notice("Your focus round is over", cx);
        }
        for round in completed {
            self.save_clock(Clock::Finished(round), cx)
        }
        cx.notify()
    }
    pub(in crate::shell) fn focus_status(&self) -> Option<String> {
        let r = self.places.hours.running.as_ref()?;
        let label = match r.session.phase {
            FocusPhase::Focus => r.name.as_str(),
            FocusPhase::Break => "Break",
            FocusPhase::LongBreak => "Long break",
        };

        let name = if label.chars().count() > 26 {
            format!("{}…", label.chars().take(25).collect::<String>())
        } else {
            label.into()
        };
        let state = if r.paused.is_some() { "Paused · " } else { "" };
        Some(format!(
            "{state}{name}  ·  {} min left",
            self.focus_minutes_left()
        ))
    }
    pub(in crate::shell) fn focus_minutes_left(&self) -> i64 {
        self.places.hours.running.as_ref().map_or(0, |r| {
            (r.session.phase_ends_ms - r.now() + 59999).max(0) / 60000
        })
    }
    pub(in crate::shell) fn allowed_left(&self) -> Option<String> {
        let r = self.places.hours.running.as_ref()?;
        let now = r.now();
        let (site, end) = r
            .session
            .allowances
            .iter()
            .filter(|(_, end)| *end > now)
            .min_by_key(|(_, end)| *end)?;
        Some(format!("{} min on {site}", (end - now + 59999) / 60000))
    }
    pub(in crate::shell) fn focus_runs(&self) -> bool {
        self.places.hours.running.is_some()
    }
    pub(in crate::shell) fn focus_paused(&self) -> bool {
        self.places
            .hours
            .running
            .as_ref()
            .is_some_and(|r| r.paused.is_some())
    }
    pub(in crate::shell) fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        let Some(r) = &mut h.running else { return };
        if let Some(at) = r.paused.take() {
            let elapsed = at.elapsed();
            r.paused_ms += elapsed.as_millis() as i64;
            r.since += elapsed;
            self.advance_focus(cx)
        } else if r.now() >= r.session.phase_ends_ms {
            self.advance_focus(cx)
        } else {
            r.paused = Some(Instant::now());
            h.wake = None;
            self.apply_gate();
            cx.notify()
        }
    }
    pub(super) fn paused_site(&self, url: &str) -> Option<String> {
        let h = &self.places.hours;
        let r = h.running.as_ref()?;
        if r.paused.is_some() {
            return None;
        }
        let site = normalize_site(url)?;
        r.session
            .blocks(&h.data.options.shut, &site, r.now())
            .then_some(site)
    }
    pub(in crate::shell) fn end_focus(&mut self, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        h.running = None;
        h.wake = None;
        cx.notify()
    }
    pub(super) fn resume_site(&mut self, site: String, end: bool, cx: &mut Context<Self>) {
        if end {
            return self.end_focus(cx);
        }
        if let Some(r) = &mut self.places.hours.running {
            r.session.allow(site, r.now());
            self.advance_focus(cx)
        }
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Shell {
    pub(in crate::shell) fn record_time(&mut self, on: bool, cx: &mut Context<Self>) {
        use zephium_core::preferences::{Preference, PreferenceValue};
        self.set(Preference::Track, PreferenceValue::Switch(on), cx);
    }

    pub(in crate::shell) fn recording_time(&self) -> bool {
        self.time_policy().0
    }

    pub(in crate::shell) fn focus_length(&self) -> u16 {
        self.places.hours.minutes.unwrap_or(25)
    }

    pub(in crate::shell) fn recorded_today(&self) -> bool {
        let h = &self.places.hours;
        h.previous == 0
            && h.loaded
            && !h.failed
            && h.read.is_none()
            && h.data
                .report
                .buckets
                .iter()
                .any(|b| b.work_ms + b.browse_ms > 0)
    }
}

#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn unfold_focus(&mut self, sites: bool, cx: &mut Context<Self>) {
        self.places.hours.dial = Some(true);
        self.places.hours.sites = sites;
        cx.notify();
    }
    pub(in crate::shell) fn fold_focus(&mut self, cx: &mut Context<Self>) {
        self.places.hours.dial = None;
        cx.notify();
    }
    pub(in crate::shell) fn round_ended(&mut self, title: &str, cx: &mut Context<Self>) {
        self.places.hours.over = Some(Over {
            task: self.planned(title),
            name: title.into(),
            minutes: 50,
        });
        cx.notify();
    }
    pub(in crate::shell) fn end_rounds(&mut self, cx: &mut Context<Self>) {
        self.places.hours.dial = None;
        self.places.hours.over = None;
        self.end_focus(cx);
    }
}

impl super::PlacesState {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn earlier_report(&self) -> bool {
        self.hours.previous == 1
            && self.hours.read.is_none()
            && !self.hours.failed
            && self.hours.loaded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_releases_the_page_and_resume_restores_the_gate() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| {
                let mut data = Overview::default();
                data.options.shut.push("news.example".into());
                s.present_time(data, cx);
                s.start_focus(25, None, cx);
                let page = "https://news.example";
                let site = s.paused_site(page).unwrap();
                s.toggle_focus(cx);
                assert!(s.paused_site(page).is_none());
                assert_eq!(s.focus_minutes_left(), 25);
                s.toggle_focus(cx);
                assert_eq!(s.paused_site(page).as_ref(), Some(&site));
                s.resume_site(site, false, cx);
                assert!(s.paused_site(page).is_none());
                s.end_focus(cx);
                assert!(s.paused_site(page).is_none())
            })
        })
    }
}
