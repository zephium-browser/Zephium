//! Attention changes at the same boundaries as the front page. The only
//! timer belongs to a running focus round, and sleeps until a visible change.
use super::{Panel, ResourceId, Shell, WorkspaceId};
use gpui::{Context, Task, Window};
use std::time::Instant;
use zephium_core::{ids::CardId, time::*};
use zephium_host::product::Clock;
mod draw;

#[derive(PartialEq)]
struct Front {
    active: bool,
    workspace: WorkspaceId,
    card: Option<CardId>,
    navigation: Option<u64>,
    failed: bool,
}
#[derive(Default)]
pub(super) struct Hours {
    observed: Option<Front>,
    week: bool,
    selected: Option<u32>,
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
    wake: Option<Task<()>>,
}
impl Hours {
    pub(super) fn reopen(&mut self) {
        self.loaded = false;
        self.selected = None;
    }
}
struct Running {
    session: FocusSession,
    since: Instant,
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
        self.session.started_ms + self.since.elapsed().as_millis() as i64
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
    pub(in crate::shell) fn account_time(&mut self, w: &Window) {
        if self.store.link.private {
            return;
        }
        let show = self.places.open.is_none() || self.panel_beside();
        let card = self.front_card().filter(|_| show);
        let page = card.and_then(|id| self.store.state.pages.cards.get(&id));
        let active =
            w.is_window_active() && w.is_visible() && self.places.open != Some(Panel::Time);
        let key = Front {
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

    pub fn present_time(&mut self, data: Overview, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        h.loaded = true;
        h.options_loaded = true;
        h.data = data;
        cx.notify();
    }
    fn hours_query(&mut self, cx: &mut Context<Self>) {
        let offset = i64::from((self.today().weekday() + 7 - super::week_start()) % 7);
        let h = &mut self.places.hours;
        let today = local().div_euclid(24 * HOUR_MS) * 24;
        let q = TimeQuery {
            from_hour: if h.week { today - offset * 24 } else { today },
            bucket_hours: if h.week { 24 } else { 1 },
            buckets: if h.week { 7 } else { 24 },
            site: None,
        };
        let read = self.store.link.clock(Clock::Report(q, h.selected));
        h.loaded = true;
        h.failed = false;
        let scope = self.store.scope().0;
        h.read = Some(cx.spawn(async move |weak, cx| {
            let result = read.await;
            let _ = weak.update(cx, |s, cx| {
                let same = s.store.scope().0 == scope;
                let h = &mut s.places.hours;
                h.read = None;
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
    fn save_clock(&mut self, call: Clock, cx: &mut Context<Self>) {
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
    fn add_site(&mut self, _: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self
            .places
            .line
            .as_ref()
            .and_then(|(v, _)| normalize_site(&v.read(cx).value()))
        else {
            return self.notice("Enter a site name", cx);
        };
        self.change_options(
            |o| {
                if !o.shut.contains(&site) {
                    o.shut.push(site)
                }
            },
            cx,
        );
        self.clear_line(w, cx)
    }
    pub fn start_focus(&mut self, minutes: u16, task: Option<ResourceId>, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("Focus is available outside private windows", cx);
        }
        let task_name = task
            .and_then(|id| self.places_task(id))
            .map(|row| row.title.to_string());
        let h = &mut self.places.hours;
        if h.running.is_some() {
            return self.show_panel(Some(Panel::Time), cx);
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
        } else if workspace.name.is_empty() {
            "Focus".into()
        } else {
            workspace.name.clone()
        };
        h.running = Some(Running {
            since: Instant::now(),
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
                    started,
                    ended: end,
                    workspace: Some(r.workspace),
                    task: r.task,
                });
            }
            if r.session.advance(end).1.is_some() {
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
        Some(format!(
            "{}  ·  {} min left",
            label,
            (r.session.phase_ends_ms - r.now() + 59999).max(0) / 60000
        ))
    }
    pub(super) fn paused_site(&self, url: &str) -> Option<String> {
        let h = &self.places.hours;
        let r = h.running.as_ref()?;
        let site = normalize_site(url)?;
        r.session
            .blocks(&h.data.options.shut, &site, r.now())
            .then_some(site)
    }
    fn end_focus(&mut self, cx: &mut Context<Self>) {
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
