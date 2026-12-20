use super::*;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Styled,
};
use zephium_host::{product as p, watching::*};
use zephium_ui::{
    parts::{
        inline::{InputEvent, InputState},
        Ask, Button, ButtonKind, ButtonSize, TextField, Tone,
    },
    sign::Sign,
    tokens::space,
};
mod list;

#[derive(Default)]
pub(super) struct Watches {
    pub rows: Vec<(Watching, Waiting)>,
    sheet: Option<Sheet>,
    listener: Option<Task<()>>,
    load: Option<Task<()>>,
    removing: Option<Key>,
    page: usize,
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
                let mut marks = HashMap::new();
                for (row, _) in &rows {
                    if let Some(plan) = &row.plan
                        && !row.remote().is_some_and(|r| r.removing)
                    {
                        let value = row.last_value().map_or("Watching", |v| &v.value);
                        marks.insert(
                            plan.options.card,
                            SharedString::from(answer::short(value, 48).to_string()),
                        );
                    }
                }
                s.board.borrow_mut().watches = marks;
                s.connected.watch.rows = rows;
                s.project_places(cx);
                s.canvas.update(cx, |_, cx| cx.notify());
                cx.notify();
            });
        }));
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
        let eligible = edit.is_none()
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
                sheet.error = Some("All local watches are in use. Remove one in Needs you first.");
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
    fn watch_choice(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        cx: &Context<Self>,
        change: impl Fn(&mut Sheet) + 'static,
    ) -> Button {
        Button::new(id, label)
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, move |s, _, cx| {
                if let Some(sheet) = &mut s.connected.watch.sheet
                    && !sheet.busy
                {
                    change(sheet);
                    cx.notify()
                }
            }))
    }
    pub(super) fn render_watch(&self, width: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let sheet = self.connected.watch.sheet.as_ref()?;
        let o = &sheet.options;
        let cloud = o.account.is_some();
        let wide = size::ask().min(width - space::s24());
        let title = if o.complete.is_some() {
            "Finish this task when"
        } else {
            "Tell me when"
        };
        let every = match o.minutes {
            60 => "Every hour",
            360 => "Every 6 hours",
            720 => "Every 12 hours",
            _ => "Every day",
        };
        let until = o.until.map_or_else(
            || "Until I stop".to_owned(),
            |t| format!("Until {}", when(t)),
        );
        let choices = div()
            .flex()
            .flex_wrap()
            .gap(space::s6())
            .child(self.watch_choice("every", every, cx, |s| {
                s.options.minutes = match s.options.minutes {
                    60 => 360,
                    360 => 720,
                    720 => 1440,
                    _ if s.options.account.is_some() => 60,
                    _ => 360,
                };
            }))
            .child(self.watch_choice("until", until, cx, |s| {
                let day = 86400000;
                s.options.until = match s.options.until {
                    None => Some(now() + 7 * day),
                    Some(t) if t - now() <= 7 * day => Some(now() + 30 * day),
                    _ => None,
                }
            }))
            .child(self.watch_choice(
                "urgent",
                if o.urgent {
                    "Urgent · notify me"
                } else {
                    "Quiet"
                },
                cx,
                |s| s.options.urgent = !s.options.urgent,
            ));
        let local=format!("On this device while Zephium is open. Up to {LOCAL_LIMIT} watches, at most once every 6 hours each.");
        let mut info = if cloud {
            "Zephium checks this public address in the cloud. Only the address, condition and schedule are sent.".to_owned()
        } else {
            local
        };
        if o.signed {
            info.push_str(" Your cookies stay here.");
        }
        if sheet.loading {
            info.push_str(" Checking your allowance…");
        }
        let mut controls = div().flex().flex_wrap().gap(space::s6());
        if let Some(a) = &sheet.allowance {
            info.push_str(&format!(
                " {} watches · {} of {} monthly checks used.",
                a.count, a.used, a.limit
            ));
            if a.used >= a.limit {
                info.push_str(" Cloud checks resume next month.");
            }
            if !o.signed && a.used < a.limit && a.count < 128 {
                controls = controls.child(self.watch_choice(
                    "cloud",
                    if cloud {
                        "Use this device"
                    } else {
                        "Watch in cloud"
                    },
                    cx,
                    |s| {
                        let o = &mut s.options;
                        if o.account.take().is_some() {
                            o.minutes = o.minutes.max(LOCAL_MINUTES)
                        } else {
                            o.account = s.allowance.as_ref().map(|a| a.account.clone())
                        }
                    },
                ));
            }
        }
        if !cloud && !self.store.link.temporary {
            controls = controls.child(self.watch_choice(
                "signed",
                if o.signed {
                    "Using my sign-in · turn off"
                } else {
                    "Use my sign-in for this site"
                },
                cx,
                |s| s.options.signed = !s.options.signed,
            ));
        }
        let mut ask = Ask::new("watch-sheet", Sign::Show, title)
            .width(wide)
            .over(o.at.url.clone())
            .inside(TextField::new(
                &sheet.input,
                "Condition",
                wide - space::s24() * 2.,
            ))
            .inside(choices)
            .inside(controls)
            .means(sheet.error.map_or(info, String::from));
        if !o.at.quote.is_empty() {
            ask = ask.fact("Here", answer::short(&o.at.quote, 120).to_string());
        }
        ask = ask
            .answer(
                Button::new("cancel-watch", "Cancel")
                    .kind(ButtonKind::Bare)
                    .on_press(self.on_shell(cx, |s, w, cx| {
                        s.close_watch(w, cx);
                    })),
            )
            .answer(
                Button::new(
                    "keep-watch",
                    if sheet.edit.is_some() {
                        "Save"
                    } else if cloud {
                        "Start in cloud"
                    } else {
                        "Start watching"
                    },
                )
                .kind(ButtonKind::Main)
                .disabled(sheet.busy)
                .on_press(self.on_shell(cx, |s, w, cx| s.keep_watch(w, cx))),
            );
        Some(
            div()
                .id("watch-cover")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(zephium_ui::tokens::ActiveLook::look(&**cx)
                    .tone
                    .well
                    .opacity(0.75))
                .child(ask)
                .into_any_element(),
        )
    }
}
