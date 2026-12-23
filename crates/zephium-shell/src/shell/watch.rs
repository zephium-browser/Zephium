use super::*;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Styled,
};
use zephium_host::{product as p, watching::*};
use zephium_ui::{
    parts::{
        inline::{InputEvent, InputState},
        place::GroupHead,
        Body, Button, ButtonKind, ButtonSize, Menu, MenuItem, Opens, TellRow, Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{radius, space},
};
mod actions;
mod list;
mod sheet;

#[derive(Default)]
pub(super) struct Watches {
    pub rows: Vec<(Watching, Waiting)>,
    sheet: Option<Sheet>,
    listener: Option<Task<()>>,
    load: Option<Task<()>>,
    removing: Option<Key>,
    page: usize,
    findings_page: usize,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub seen: super::check::Target,
    archive: bool,
    pub spot: Option<(CardId, String, String)>,
}
struct Sheet {
    options: Options,
    edit: Option<Key>,
    input: Entity<InputState>,
    allowance: Option<Allowance>,
    loading: bool,
    busy: bool,
    error: Option<&'static str>,
    _subscription: Subscription,
    _probe: Option<Task<()>>,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
fn when(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%b %-d, %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
pub(super) fn request(words: &str) -> Option<&str> {
    let s = words.trim();
    for start in ["tell me when ", "watch this when ", "when ", "until "] {
        if s.get(..start.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(start))
        {
            let tail = s[start.len()..].trim();
            if Rule::parse(tail).is_some() {
                return Some(tail);
            }
        }
    }
    None
}

impl Shell {
    pub(super) fn follow_watches(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        let mut status = self.store.link.watch_status();
        self.connected.watch.listener = Some(cx.spawn(async move |this, cx| {
            while status.changed().await.is_ok() {
                if this.update(cx, |s, cx| s.load_watches(cx)).is_err() {
                    break;
                }
            }
        }));
    }
    pub(super) fn load_watches(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        let scope = self.store.state.canvas.scope;
        let read = self.store.link.watches();
        self.connected.watch.load = Some(cx.spawn(async move |this, cx| {
            let Ok(rows) = read.await else { return };
            let _ = this.update(cx, move |s, cx| {
                if s.store.state.canvas.scope != scope || s.connected.watch.rows == rows {
                    return;
                }
                s.set_watches(rows);
                s.project_pieces(cx);
                s.project_places(cx);
                s.canvas.update(cx, |_, cx| cx.notify());
                cx.notify();
            });
        }));
    }
    fn set_watches(&mut self, rows: Vec<(Watching, Waiting)>) {
        let mut marks = HashMap::new();
        for (row, _) in &rows {
            if let Some(plan) = &row.plan
                && !row.remote().is_some_and(|r| r.removing)
            {
                let value = if row.paused {
                    "Paused".into()
                } else {
                    row.last_value()
                        .map_or_else(|| "Watching".into(), |v| value(&v.value))
                };
                marks.insert(
                    plan.options.card,
                    SharedString::from(answer::short(&value, 48)),
                );
            }
        }
        self.board.borrow_mut().watches = marks;
        self.connected.watch.rows = rows;
    }
    pub(super) fn watchable(&self, id: CardId) -> Option<p::PagePlace> {
        if self.store.link.private
            || self.store.link.temporary
                && !(cfg!(all(debug_assertions, feature = "check-app"))
                    && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("watch"))
        {
            return None;
        }
        match self.card(id)?.kind {
            CardKind::Page(_) => {
                let url = self.card_url(id)?;
                watch_address(&url).then(|| p::PagePlace {
                    url,
                    selector: "main".into(),
                    quote: String::new(),
                })
            }
            CardKind::Piece(piece) => self
                .store
                .state
                .attention
                .workflows
                .values()
                .flat_map(|f| f.collects.iter())
                .find(|c| c.id == piece)
                .map(|c| c.at.clone()),
            _ => None,
        }
    }
    pub(super) fn watch_card(
        &mut self,
        id: CardId,
        words: &str,
        complete: Option<p::ResourceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut at) = self.watchable(id) else {
            return self.notice("Choose a secure page in an ordinary window.", cx);
        };
        if self.open_page_id() == Some(id)
            && let Some(marked) = self
                .front
                .tools
                .about
                .as_ref()
                .and_then(|a| a.marked.as_ref())
        {
            at.quote = marked.to_string();
        }
        let options = Options {
            at,
            card: id,
            words: words.to_owned(),
            minutes: LOCAL_MINUTES,
            until: None,
            urgent: false,
            signed: false,
            complete,
            account: None,
        };
        self.watch_sheet(options, None, window, cx);
    }
    fn watch_sheet(
        &mut self,
        options: Options,
        edit: Option<Key>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.close(window, cx);
        if let Some(id) = self.open_page_id() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(options.words.clone()));
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |s, _, event: &InputEvent, w, cx| match event {
                    InputEvent::PressEnter { .. } => s.keep_watch(w, cx),
                    InputEvent::Change => {
                        if let Some(sheet) = &mut s.connected.watch.sheet {
                            sheet.error = None;
                        }
                        cx.notify()
                    }
                    _ => {}
                },
            );
        input.update(cx, |i, cx| {
            i.focus(window, cx);
            i.select_all(window, cx);
        });
        let eligible = !self.store.link.temporary
            && edit.is_none()
            && options.at.quote.is_empty()
            && options.at.selector == "main"
            && public_address(&options.at.url);
        let probe = eligible.then(|| {
            let read = self.store.link.watch_allowance();
            cx.spawn(async move |this, cx| {
                let allowance = read.await;
                let _ = this.update(cx, |s, cx| {
                    if let Some(sheet) = &mut s.connected.watch.sheet {
                        sheet.loading = false;
                        sheet.allowance = allowance.filter(|a| a.limit > 0);
                        cx.notify();
                    }
                });
            })
        });
        self.connected.watch.sheet = Some(Sheet {
            options,
            edit,
            input,
            allowance: None,
            loading: eligible,
            busy: false,
            error: None,
            _subscription: subscription,
            _probe: probe,
        });
        cx.notify();
    }
    pub(super) fn plans_watch(&self) -> bool {
        self.connected.watch.sheet.is_some()
    }
    pub(super) fn close_watch(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.connected.watch.sheet.take().is_none() {
            return false;
        }
        self.return_focus(w, cx);
        cx.notify();
        true
    }
    pub(super) fn keep_watch(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.connected.watch.sheet else {
            return;
        };
        if sheet.busy {
            return;
        }
        let mut o = sheet.options.clone();
        let words = sheet.input.read(cx).value();
        o.words = request(&words).unwrap_or(words.trim()).to_owned();
        if o.target().is_none() {
            sheet.error=Some("Try “this changes”, “under $900”, “they release 2.0”, “it says Available” or “this is merged”.");
            return cx.notify();
        }
        let ask = if let Some(key) = sheet.edit {
            WatchAsk::Edit(key, Box::new(o))
        } else {
            if o.account.is_none()
                && self
                    .connected
                    .watch
                    .rows
                    .iter()
                    .filter(|(r, _)| r.remote().is_none())
                    .count()
                    >= LOCAL_LIMIT
            {
                sheet.error =
                    Some("All local watches are in use. Remove one under the bell first.");
                return cx.notify();
            }
            let Some(changed) = self.store.state.canvas.bindings.cards.get(&o.card).copied() else {
                return;
            };
            WatchAsk::Pin(changed, Box::new(o))
        };
        sheet.busy = true;
        let input = sheet.input.clone();
        self.then(m::Ask::Watch(ask), move |s, done, w, cx| {
            s.load_watches(cx);
            if let Some(sheet) = &mut s.connected.watch.sheet
                && sheet.input == input
            {
                if done.is_some() {
                    s.close_watch(w, cx);
                } else {
                    sheet.busy = false;
                    sheet.error = Some("Couldn’t save this watch. Check the page and your limit.");
                    cx.notify();
                }
            }
        });
        cx.notify();
    }
}

fn value(raw: &str) -> String {
    if let Some((n, c)) = raw.split_once(' ')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        match c {
            "USD" => return format!("${n}"),
            "GBP" => return format!("£{n}"),
            "EUR" => return format!("€{n}"),
            _ => {}
        }
    }
    raw.to_owned()
}

fn site(url: &str) -> String {
    crate::media::site_name(url)
        .filter(|name| name.parse::<std::net::IpAddr>().is_err())
        .unwrap_or_else(|| "Local page".into())
}

impl Shell {
    fn watch_icon(&self, o: &Options, cx: &Context<Self>) -> AnyElement {
        let host = crate::media::site(&o.at.url);
        if let Some(img) = self.board.borrow().media.icon(o.card, host.as_deref()) {
            return gpui::img(img)
                .size(size::icon_m())
                .flex_none()
                .into_any_element();
        }
        let look = zephium_ui::tokens::ActiveLook::look(&**cx);
        Glyph::new(Sign::Page)
            .size(size::icon_m())
            .color(look.ink.secondary)
            .into_any_element()
    }
}

#[cfg(debug_assertions)]
impl Shell {
    #[cfg(test)]
    pub(in crate::shell) fn pretend_rows(
        &mut self,
        rows: Vec<(Watching, Waiting)>,
        cx: &mut Context<Self>,
    ) {
        self.connected.watch.load = None;
        self.set_watches(rows);
        cx.notify();
    }
    pub fn pretend_watch(
        &mut self,
        rows: Vec<(Watching, Waiting)>,
        sheet: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.store.link.temporary || self.store.link.private {
            return;
        }
        self.connected.watch.load = None;
        if sheet && let Some(o) = rows.first().and_then(|(r, _)| r.plan.as_ref()) {
            self.watch_sheet(o.options.clone(), None, w, cx);
        } else {
            self.set_watches(rows);
            self.project_places(cx);
            self.canvas.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
    }
}
