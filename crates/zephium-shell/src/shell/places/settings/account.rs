use super::super::PlaceIntent;
use super::*;
use zephium_host::settings::{
    account::{Model, Reply, Request, Summary},
    provider::{Connection, Edit, Here, OWN},
};

#[derive(Default)]
pub(super) struct State {
    signed: Option<Summary>,
    checked: bool,
    needs_login: bool,
    message: Option<&'static str>,
    working: Option<gpui::Task<()>>,
    models: Vec<Model>,
    provider: Option<String>,
    key_task: Option<gpui::Task<()>>,
    fields: Option<[Entity<InputState>; 3]>,
    here: Vec<Here>,
    looking: Option<gpui::Task<()>>,
    #[cfg(test)]
    pretends: bool,
}
impl State {
    /// The connected model and the place it answers from.
    fn own(&self) -> Option<(&str, &str)> {
        let (model, base) = self.provider.as_ref()?.split_once(" · ")?;
        let host = base.split("://").last().unwrap_or(base);
        let host = host.trim_end_matches('/').trim_end_matches("/v1");
        Some((model, host))
    }
    /// What the pictures show, without an account and without a key.
    #[cfg(test)]
    pub(super) fn pretend(
        &mut self,
        signed: Option<Summary>,
        message: Option<&'static str>,
        provider: Option<&str>,
        here: Vec<Here>,
    ) {
        self.checked = signed.is_some() || message.is_none();
        self.signed = signed;
        self.message = message;
        self.provider = provider.map(str::to_owned);
        self.here = here;
        self.working = None;
        self.key_task = None;
        self.looking = None;
        self.pretends = true;
    }
    pub(super) fn leave(&mut self) {
        self.fields = None;
        self.here = Vec::new();
        self.looking = None;
        self.working = None;
        self.signed = None;
        self.checked = false;
        self.needs_login = false;
        self.message = None;
    }
}
const ACCOUNT:&str="account log in login sign in email subscription change plan bill payment usage questions searches voice minutes credits devices sign out delete";
const PROVIDER: &str =
    "agent model provider api key connection server own bring your own reconnect remove thinking effort reasoning";
fn row(words: &str, row: SettingRow) -> Row {
    (words.to_owned(), row.into_any_element())
}

impl Shell {
    pub(super) fn read_account(&mut self, request: Request, cx: &mut Context<Self>) {
        if self.store.link.private || self.everyday.settings.account.working.is_some() {
            return;
        }
        let models = matches!(request, Request::Models);
        let read = self.store.link.account(request);
        let state = &mut self.everyday.settings.account;
        state.message = None;
        state.needs_login = false;
        state.working = Some(cx.spawn(async move |this, cx| {
            let reply = tokio::spawn(read)
                .await
                .unwrap_or(Err("Couldn’t check your account."));
            let _ = this.update(cx, |this, cx| {
                let settings = &mut this.everyday.settings;
                let state = &mut settings.account;
                state.working = None;
                cx.notify();
                if this.store.link.private
                    || this.places.open != Some(Panel::Settings)
                    || (!models && settings.group != Group::Account)
                {
                    return;
                }
                match reply {
                    Ok(Reply::In(summary)) => {
                        state.checked = true;
                        state.signed = Some(summary);
                    }
                    Ok(Reply::Out) => {
                        state.signed = None;
                        state.models.clear();
                        state.checked = true;
                        if models {
                            state.needs_login = true;
                            state.message = Some("Sign in to see the available models.")
                        }
                    }
                    Ok(Reply::Models(list)) => {
                        state.models = list;
                        if state.models.is_empty() {
                            state.message = Some("No answering models are available.")
                        }
                    }
                    Ok(Reply::Payment(link)) => cx.open_url(link.as_str()),
                    Ok(Reply::Wait(_)) => {
                        state.message = Some("Too many requests. Please try again later.")
                    }
                    Ok(Reply::Code(..) | Reply::Deleted | Reply::Verified) => (),
                    Err(message) => state.message = Some(message),
                }
            });
        }));
        cx.notify();
    }
    pub(super) fn account_parts(&self, cx: &Context<Self>) -> Vec<Part> {
        let state = &self.everyday.settings.account;
        if self.everyday.settings.group != Group::Account {
            let row = row(
                ACCOUNT,
                SettingRow::new("go-account", "Account, plan and devices").control(
                    Button::new("show-account", self.tr("Open"))
                        .on_press(act(cx, |this, w, cx| {
                            this.turn_group(Group::Account, w, cx)
                        })),
                ),
            );
            return vec![Part::new("", vec![row])];
        }
        let busy = state.working.is_some();
        let again = || {
            Button::new("read-account", "Try again")
                .on_press(act(cx, |this, _, cx| this.read_account(Request::Read, cx)))
        };
        let Some(s) = &state.signed else {
            let mut first = SettingRow::new("no-account", "You’re signed out")
                .about("Optional. Sign in to use Zephium’s models.")
                .error(state.message);
            if !self.keeps_keys() {
                first = first.about("You can’t sign in from a temporary window.");
            } else if busy && !state.checked {
                first = SettingRow::new("reading-account", self.tr("Zephium account"))
                    .about(self.tr("Checking…"))
                    .control(zephium_ui::parts::RunMark::new(
                        zephium_ui::parts::RunState::Working(Turning::Going),
                    ));
            } else if state.message.is_some() && !state.checked {
                first = SettingRow::new("reading-account", self.tr("Zephium account"))
                    .error(state.message)
                    .control(again());
            } else {
                first = first.control(
                    Button::new("sign-in-account", "Sign in")
                        .kind(ButtonKind::Main)
                        .on_press(act(cx, Self::show_sign_in)),
                );
            }
            return vec![Part::new("", vec![row(ACCOUNT, first)])];
        };

        let named = !s.person.is_empty();
        let who = if named { &s.person } else { &s.email };
        let about = if named {
            s.email.as_str()
        } else {
            self.tr("Signed in")
        };
        let mut who = SettingRow::new("account-name", who.clone())
            .about(about.to_owned())
            .error(state.message);
        who = if state.message.is_some() && !busy {
            who.control(again())
        } else {
            who.control(
                Button::new("end-session", "Sign out…")
                    .disabled(busy)
                    .on_press(act(cx, |this, w, cx| {
                        this.confirm_change(
                        w,
                        "Sign out of Zephium on this computer? Every profile here is signed out."
                            .into(),
                        "Sign out",
                        |this, cx| this.read_account(Request::SignOut, cx),
                        cx,
                    )
                    })),
            )
        };
        let mut parts = vec![Part::new("", vec![row(ACCOUNT, who)])];

        let mut plan = Vec::new();
        if s.plan.is_some() || s.billing {
            let name = s.plan.clone().unwrap_or_else(|| self.tr("Plan").into());
            let mut buttons = div().flex().gap(space::s8());
            if s.billing && s.paid {
                buttons = buttons.child(
                    Button::new("manage-pay", "Payment and invoices")
                        .kind(ButtonKind::Bare)
                        .disabled(busy)
                        .on_press(act(cx, |this, _, cx| {
                            this.read_account(Request::Payment, cx)
                        })),
                );
            }
            if s.billing {
                buttons = buttons.child(Button::new("view-pricing", "See plans").on_press(act(
                    cx,
                    |this, w, cx| {
                        this.open_from_place(
                            "https://zephium.app/pricing".into(),
                            "Zephium plans".into(),
                            w,
                            cx,
                        )
                    },
                )));
            }
            plan.push(row(
                "plan bill billing subscription change upgrade payment invoice card",
                SettingRow::new("current-plan", name).control(buttons),
            ));
        }
        if let Some(usage) = &s.usage {
            plan.push(row(
                "usage credits used allowance",
                SettingRow::new("account-used", self.tr("Usage")).about(usage.clone()),
            ))
        }
        if !plan.is_empty() {
            parts.push(Part::new("Plan", plan));
        }

        let words = "devices sessions signed in sign out";
        let devices = match &s.devices {
            None => vec![row(
                words,
                SettingRow::new("devices", "Your devices")
                    .error(Some("Your devices couldn’t be read."))
                    .control(again()),
            )],
            Some(devices) => devices
                .iter()
                .enumerate()
                .map(|(i, device)| {
                    let line = SettingRow::new(("device", i), device.name.clone());
                    if device.current {
                        return row(words, line.about(self.tr("This device")));
                    }
                    let id = device.id.clone();
                    let out = Button::new(("revoke", i), "Sign out…")
                        .kind(ButtonKind::Bare)
                        .disabled(busy)
                        .on_press(act(cx, move |this, w, cx| {
                            let id = id.clone();
                            this.confirm_change(
                                w,
                                "Sign out that device?".into(),
                                "Sign out",
                                move |this, cx| this.read_account(Request::Revoke(id), cx),
                                cx,
                            )
                        }));
                    row(words, line.control(out))
                })
                .collect(),
        };
        if !devices.is_empty() {
            parts.push(Part::new("Your devices", devices));
        }

        let deletion = (s.id.clone(), s.email.clone());
        let gone = SettingRow::new("account-removal", self.tr("Delete account"))
            .about("Removes your account and its data. Nothing on this computer is deleted.")
            .control(
                Button::new("delete-account", "Delete…")
                    .disabled(busy)
                    .on_press(act(cx, move |this, w, cx| {
                        this.account_form(Some(deletion.clone()), None, w, cx)
                    })),
            );
        parts.push(Part::new("", vec![row("delete account remove", gone)]));
        parts
    }

    pub(super) fn model_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let state = &self.everyday.settings.account;
        let selected = self.word(P::AnswerModel, "");
        let mut options = vec![(self.tr("Automatic").into(), V::Text(String::new()))];
        if state.provider.is_some() || selected == OWN {
            let own = state.own().map_or("My own model", |(model, _)| model);
            options.push((own.to_owned().into(), V::Text(OWN.into())));
        }
        options.extend(
            state
                .models
                .iter()
                .filter(|m| m.plan.is_none())
                .map(|m| (m.name.clone().into(), V::Text(m.id.clone()))),
        );
        if !options.iter().any(|(_, v)| v == &V::Text(selected.clone())) {
            options.push((selected.clone().into(), V::Text(selected.clone())))
        }
        let chosen = options
            .iter()
            .position(|(_, v)| v == &V::Text(selected.clone()))
            .unwrap_or_default();
        let mut rows = vec![(
            PROVIDER.into(),
            self.choice(
                P::AnswerModel,
                "Answering model",
                if selected == OWN {
                    match state.own() {
                        Some((_, host)) => format!("Your own, from {host}."),
                        None => "Not connected. Check Connections.".into(),
                    }
                } else {
                    String::new()
                },
                options,
                chosen,
                cx,
            ),
        )];
        if self.keeps_keys() {
            // The list is read by itself; only what stops it is said.
            let busy = state.working.is_some();
            if state.needs_login {
                rows.push(row(
                    PROVIDER,
                    SettingRow::new("catalog", "More models")
                        .about("Sign in to add Zephium’s models.")
                        .control(
                            Button::new("read-models", "Sign in")
                                .disabled(busy)
                                .on_press(act(cx, |this, w, cx| {
                                    this.sign_in(w, cx, |this, _, cx| {
                                        this.read_account(Request::Models, cx)
                                    });
                                })),
                        ),
                ));
            } else if state.message.is_some() {
                rows.push(row(
                    PROVIDER,
                    SettingRow::new("catalog", "More models")
                        .error(state.message)
                        .control(
                            Button::new("read-models", "Try again")
                                .disabled(busy)
                                .on_press(act(cx, |this, _, cx| {
                                    this.read_account(Request::Models, cx)
                                })),
                        ),
                ));
            }
            if state.provider.is_none() {
                rows.push(row(
                    PROVIDER,
                    SettingRow::new("own-model", "A model of your own")
                        .about("Use your own API key or a local model.")
                        .control(
                            Button::new("own-provider", "Connect…")
                                .on_press(act(cx, |this, w, cx| {
                                    this.turn_group(Group::Connections, w, cx)
                                })),
                        ),
                ));
            }
        }
        let of = state.models.iter().find(|m| m.id == selected);
        let steps = match of {
            None if !selected.is_empty() => vec![],
            of => crate::shell::field::models::steps(of.map(|m| &m.levels[..])),
        };
        if steps.len() > 1 {
            let choice = self.word(P::Thinking, "auto");
            let modes = steps.iter().map(|id| {
                let name = crate::shell::field::models::level(id).0;
                (self.tr(name).into(), V::Text((*id).into()))
            });
            rows.push((
                "how thorough effort reasoning thinking think harder quick".into(),
                self.choice(
                    P::Thinking,
                    "How thorough",
                    "The longer it thinks, the more credits it uses.".into(),
                    modes.collect(),
                    (steps.iter().position(|id| *id == choice))
                        .or_else(|| steps.iter().position(|id| *id == "auto"))
                        .unwrap_or_default(),
                    cx,
                ),
            ));
        }
        rows
    }
    /// Whether a model of one's own is connected, so that its page says so.
    pub(super) fn read_provider(&mut self, cx: &mut Context<Self>) {
        if self.keeps_keys() && self.everyday.settings.account.provider.is_none() {
            self.edit_provider(Edit::Read, cx)
        }
    }

    fn edit_provider(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let asked = !matches!(edit, Edit::Read);
        let remove = matches!(edit, Edit::Remove);
        let save = matches!(edit, Edit::Save(_));
        let state = &mut self.everyday.settings.account;
        if state.key_task.is_some() {
            return;
        }
        let query = self.store.link.provider(edit);
        state.fields = None;
        state.key_task = Some(cx.spawn(async move |this, cx| {
            let result = tokio::spawn(query)
                .await
                .unwrap_or(Err("Couldn’t change your connection."));
            let _ = this.update(cx, |this, cx| {
                this.everyday.settings.account.key_task = None;
                match result {
                    Ok(label) => {
                        this.everyday.settings.account.provider = label;
                        if save {
                            this.set(P::AnswerModel, V::Text(OWN.into()), cx)
                        }
                        if remove && this.word(P::AnswerModel, "") == OWN {
                            this.set(P::AnswerModel, V::Text(String::new()), cx)
                        }
                    }
                    Err(message) if asked => this.notice(message, cx),
                    Err(_) => {}
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    pub(super) fn connection_parts(&self, cx: &Context<Self>) -> Vec<Part> {
        vec![
            Part::new("A model of your own", self.provider_rows(cx)),
            Part::new("Agents on this computer", self.outside_rows(cx)),
        ]
    }

    /// Whether this window may keep a sign-in or a key.
    fn keeps_keys(&self) -> bool {
        #[cfg(test)]
        if self.everyday.settings.account.pretends {
            return true;
        }
        self.store.link.persistent()
    }

    pub(super) fn provider_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The address and the model stay; only the key is never shown
        // again.
        let known = self.everyday.settings.account.provider.clone();
        let known = known.unwrap_or_default();
        let (model, base) = known.split_once(" · ").unwrap_or_default();
        let fields = [
            ("https://example.com/v1", base),
            ("Model name", model),
            ("API key", ""),
        ];
        self.everyday.settings.account.fields = Some(fields.map(|(hint, now)| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(hint)
                    .masked(hint == "API key")
                    .default_value(now.to_owned())
            })
        }));
    }

    /// What the pictures show, without an account and without a key.
    #[cfg(test)]
    pub(in crate::shell) fn pretend_account(
        &mut self,
        signed: Option<Summary>,
        message: Option<&'static str>,
        provider: Option<&str>,
        here: Vec<Here>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.everyday.settings.account;
        state.pretend(signed, message, provider, here);
        cx.notify()
    }

    #[cfg(test)]
    pub(in crate::shell) fn connect_a_model(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.provider_form(w, cx);
        cx.notify()
    }

    /// Asks this computer for a model server, once, while the form is open.
    fn look_here(&mut self, cx: &mut Context<Self>) {
        let found = self.store.link.servers_here();
        self.everyday.settings.account.looking = Some(cx.spawn(async move |this, cx| {
            let found = tokio::spawn(found).await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.everyday.settings.account.here = found;
                this.everyday.settings.account.looking = None;
                cx.notify()
            });
        }));
    }

    fn here_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let servers = self.everyday.settings.account.here.iter().enumerate();
        servers
            .map(|(n, server)| {
                let items = server.models.iter().enumerate().map(|(i, model)| {
                    let (base, model) = (server.base, model.clone());
                    MenuItem::new(("model-here", i), model.clone()).on_press(act(
                        cx,
                        move |this, _, cx| match Connection::new(
                            base.into(),
                            model.clone(),
                            String::new(),
                        ) {
                            Ok(v) => this.edit_provider(Edit::Save(v), cx),
                            Err(message) => this.notice(message, cx),
                        },
                    ))
                });
                let menu = Menu::new(("models-here", n), size::kept() * 2.2).group(items.collect());
                let choose = Opens::new(
                    ("choose-here", n),
                    move |open, press| {
                        MenuButton::new(("model-from-here", n), "Choose a model")
                            .open(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight);
                let name = format!("{} is running on this computer", server.name);
                row(
                    PROVIDER,
                    SettingRow::new(("server-here", n), name)
                        .about("Runs locally, so what you ask stays here. No key needed.")
                        .control(choose),
                )
            })
            .collect()
    }

    fn provider_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let mut rows = vec![];
        if self.keeps_keys() {
            let state = &self.everyday.settings.account;
            let busy = state.key_task.is_some();
            if let Some([base, model, key]) = &state.fields {
                rows.extend(self.here_rows(cx));
                for (n, (field, name, about)) in [
                    (
                        base,
                        "Address",
                        "Your provider’s API URL (must support tools).",
                    ),
                    (model, "Model", "Exactly as your provider writes it."),
                    (
                        key,
                        "Key",
                        "Stored by your system. Local models may not need one.",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    rows.push(row(
                        PROVIDER,
                        SettingRow::new(("provider-field", n), name)
                            .about(about)
                            .control(TextField::new(field, name, size::kept() * 2.2)),
                    ));
                }
                // The one maker that says for how long it keeps what it gets.
                let kept = url::Url::parse(base.read(cx).value().trim())
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .is_some_and(|host| {
                        host == "anthropic.com" || host.ends_with(".anthropic.com")
                    });
                let (base, model, key) = (base.clone(), model.clone(), key.clone());
                let cancel = Button::new("cancel-provider", self.tr("Cancel"))
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |this, _, cx| {
                        this.everyday.settings.account.fields = None;
                        cx.notify()
                    }));
                let save = Button::new("save-provider", "Save and use")
                    .kind(ButtonKind::Main)
                    .on_press(act(cx, move |this, _, cx| {
                        match Connection::new(
                            base.read(cx).value().trim().into(),
                            model.read(cx).value().trim().into(),
                            key.read(cx).text().to_string(),
                        ) {
                            Ok(v) => this.edit_provider(Edit::Save(v), cx),
                            Err(message) => this.notice(message, cx),
                        }
                    }));
                rows.push(row(
                    PROVIDER,
                    SettingRow::new("provider-save", "Your data")
                        .about(if kept {
                            "Your questions and the pages you share go straight to Anthropic, which keeps them for 30 days."
                        } else {
                            "Your questions and the pages you share go straight to this service."
                        })
                        .control(div().flex().gap(space::s8()).child(cancel).child(save)),
                ));
                return rows;
            }
            let connect = Button::new(
                "connect-provider",
                if state.provider.is_some() {
                    "Change…"
                } else {
                    "Connect…"
                },
            )
            .disabled(busy)
            .on_press(act(cx, |this, w, cx| {
                this.provider_form(w, cx);
                this.look_here(cx);
                cx.notify()
            }));
            let used = self.word(P::AnswerModel, "") == OWN;
            let mut controls = div().flex().gap(space::s8());
            if state.provider.is_some() {
                controls = controls.child(
                    Button::new("remove-provider", "Remove…")
                        .kind(ButtonKind::Bare)
                        .disabled(busy)
                        .on_press(act(cx, |this, w, cx| {
                            this.confirm_setting(
                                w,
                                "Disconnect this model and remove its key?".into(),
                                |this, cx| this.edit_provider(Edit::Remove, cx),
                                cx,
                            )
                        })),
                );
            }
            if state.provider.is_some() && !used {
                controls = controls.child(Button::new("use-provider", "Use this model").on_press(
                    act(cx, |this, _, cx| {
                        this.set(P::AnswerModel, V::Text(OWN.into()), cx)
                    }),
                ));
            }
            let (name, about) = match state.own() {
                Some((model, host)) => {
                    let used = if used { "In use." } else { "Not in use." };
                    (model.to_owned(), format!("From {host}. {used}"))
                }
                None => (
                    "No model connected".to_owned(),
                    "Use your own API key or a local model.".to_owned(),
                ),
            };
            rows.push(row(
                PROVIDER,
                SettingRow::new("provider", name)
                    .about(about)
                    .control(controls.child(connect)),
            ));
        }
        if !self.keeps_keys() {
            rows.push(row(
                PROVIDER,
                SettingRow::new("temporary-provider", "No model connected")
                    .about("Not available in temporary windows."),
            ));
        }
        rows
    }

    fn outside_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let mut rows = vec![];
        if let Some(host) = self.connected.outside.clone() {
            let on = host.enabled();
            let failed = host.failed();
            let name = "Let other agents connect";
            let about = if on {
                "Each asks first and stays in one space."
            } else {
                "Off. Agents you allowed before are paused."
            };
            let setting = self.connected.setting.is_some();
            let weak = cx.weak_entity();
            let change = move |to: bool, cx: &mut gpui::App| {
                let host = host.clone();
                let _ = weak.update(cx, |this, cx| {
                    this.connected.setting = Some(cx.spawn(async move |this, cx| {
                        let result = host.enable(to).await;
                        let _ = this.update(cx, |this, cx| {
                            this.connected.setting = None;
                            if result.is_err() {
                                this.notice("Couldn’t change access.", cx)
                            }
                            cx.notify()
                        });
                    }));
                    cx.notify()
                });
            };
            let mut line = SettingRow::new("outside", name).about(about);
            line = if failed {
                line.error(Some("Couldn’t start the connection.")).control(
                    Button::new("outside-again", "Try again")
                        .disabled(setting)
                        .on_press(move |_, cx| change(true, cx)),
                )
            } else {
                line.control(
                    Switch::new("outside-switch", name, on)
                        .disabled(setting)
                        .on_change(move |to, _, cx| change(to, cx)),
                )
            };
            rows.push(row(
                "outside local agents connection access command line",
                line,
            ));
        }
        if self.work.coders.iter().flatten().next().is_some() {
            rows.push((
                "coding agents canvas workspace pages cards tools".into(),
                self.switch(
                    P::SessionTools,
                    "Show coding agents the workspace they work in",
                    self.is_on(P::SessionTools, true),
                    "They can read its pages, search, and put cards on it. A page you are \
                     signed in to still needs your yes.",
                    cx,
                ),
            ));
        }
        // Each program of the person keeps what they set up for it to itself.
        let kept = self.word(P::OwnSetup, "");
        for coder in self.work.coders.iter().flatten() {
            let Some(kind) = coder.kind() else { continue };
            let on = kept.lines().any(|k| k == kind);
            let name = format!("Use your own {} setup", coder.name);
            let about = "Its servers, plugins and hooks can then run commands and use the \
                         network without asking.";
            let weak = cx.weak_entity();
            let switch = Switch::new(SharedString::from(format!("own-{kind}")), name.clone(), on)
                .on_change(move |to, _, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        let kept = s.word(P::OwnSetup, "");
                        let all = kept
                            .lines()
                            .filter(|k| *k != kind)
                            .chain(to.then_some(kind));
                        let all: Vec<_> = all.collect();
                        s.set(P::OwnSetup, V::Text(all.join("\n")), cx);
                    });
                });
            rows.push(row(
                "coding agents own setup servers plugins hooks commands network",
                SettingRow::new(SharedString::from(format!("own-row-{kind}")), name)
                    .about(about)
                    .control(switch),
            ));
        }
        for (i, o) in self
            .places
            .tasks
            .outside
            .iter()
            .filter(|o| !o.cut)
            .enumerate()
        {
            let id = o.id;
            let about = std::iter::once(o.seen.to_string())
                .chain(o.may.iter().map(ToString::to_string))
                .collect::<Vec<_>>()
                .join(" · ");
            rows.push(row(
                "outside agents connections remove cut access",
                SettingRow::new(("outside-client", i), o.name.clone())
                    .about(about)
                    .control(
                        div()
                            .flex()
                            .gap(space::s8())
                            .when_some(o.works, |row, works| {
                                row.child(
                                    Button::new(
                                        ("work-client", i),
                                        if works {
                                            "Make read-only"
                                        } else {
                                            "Allow actions"
                                        },
                                    )
                                    .on_press(act(
                                        cx,
                                        move |this, w, cx| {
                                            this.place_intent(
                                                PlaceIntent::LetWork(id, !works),
                                                w,
                                                cx,
                                            )
                                        },
                                    )),
                                )
                            })
                            .child(Button::new(("cut-client", i), "Remove").on_press(act(
                                cx,
                                move |this, w, cx| {
                                    this.place_intent(PlaceIntent::CutAccess(id), w, cx)
                                },
                            ))),
                    ),
            ));
        }
        if self.connected.outside.is_none() {
            rows.push(row(
                "local outside agent connections access",
                SettingRow::new("local-agents", "Who may work here")
                    .about("Other agents on this computer ask for it in your main profile.")
                    .control(
                        Button::new("go-agents", "Open").on_press(act(cx, |this, _, cx| {
                            this.show_panel(Some(Panel::Knows), cx)
                        })),
                    ),
            ));
        }
        rows
    }
}
