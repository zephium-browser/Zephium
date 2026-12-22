use super::super::PlaceIntent;
use super::*;
use zephium_host::settings::{
    account::{Model, Reply, Request, Summary},
    provider::{Connection, Edit, OWN},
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
}
impl State {
    pub(super) fn leave(&mut self) {
        self.fields = None;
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
    pub(super) fn account_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let state = &self.everyday.settings.account;
        if self.everyday.settings.group != Group::Account {
            return vec![row(
                ACCOUNT,
                SettingRow::new("go-account", "Account, plan and devices").control(
                    Button::new("show-account", self.tr("Open"))
                        .on_press(act(cx, |this, w, cx| {
                            this.turn_group(Group::Account, w, cx)
                        })),
                ),
            )];
        }
        let busy = state.working.is_some();
        let refresh = Button::new(
            "read-account",
            if busy {
                self.tr("Checking…")
            } else {
                self.tr("Refresh")
            },
        )
        .disabled(busy)
        .on_press(act(cx, |this, _, cx| this.read_account(Request::Read, cx)));
        let Some(s) = &state.signed else {
            if !state.checked && self.store.link.persistent() {
                return vec![row(
                    ACCOUNT,
                    SettingRow::new("reading-account", self.tr("Zephium account"))
                        .error(state.message)
                        .control(refresh),
                )];
            }
            let about = concat!(
                "Browse and save pages on this device.\n",
                "Keep notes, tasks and spaces without an account.\n",
                "Sign in to use Zephium’s hosted models and see usage."
            );
            let mut first = SettingRow::new("no-account", "You’re signed out")
                .about(about)
                .error(state.message);
            if self.store.link.persistent() {
                first = first.control(
                    Button::new("sign-in-account", "Sign in")
                        .kind(ButtonKind::Main)
                        .on_press(act(cx, Self::show_sign_in)),
                );
            } else {
                first = first.about(
                    "Browse, save pages and take notes here. Temporary windows keep no sign-in.",
                )
            }
            return vec![row(ACCOUNT, first)];
        };
        let mut rows = vec![row(
            ACCOUNT,
            SettingRow::new(
                "account-name",
                if s.person.is_empty() {
                    s.email.clone()
                } else {
                    s.person.clone()
                },
            )
            .about(if s.person.is_empty() {
                self.tr("Signed in").into()
            } else {
                s.email.clone()
            })
            .error(state.message)
            .control(refresh),
        )];
        if let Some(plan) = &s.plan {
            rows.push(row(
                "plan bill subscription",
                SettingRow::new("current-plan", self.tr("Plan")).about(plan.clone()),
            ));
        }
        if let Some(usage) = &s.usage {
            rows.push(row(
                "usage credits used allowance",
                SettingRow::new("account-used", self.tr("Usage")).about(usage.clone()),
            ))
        }
        if s.billing {
            rows.push(row(
                "subscription billing change plan upgrade",
                SettingRow::new("account-plan", self.tr("Change plan")).control(
                    Button::new("view-pricing", "View plans").on_press(act(cx, |this, w, cx| {
                        this.open_from_place(
                            "https://zephium.app/pricing".into(),
                            "Zephium plans".into(),
                            w,
                            cx,
                        )
                    })),
                ),
            ));
            if s.paid {
                rows.push(row(
                    "payment billing subscription card invoice",
                    SettingRow::new("payment", "Payment and invoices").control(
                        Button::new("manage-pay", "Manage payment")
                            .disabled(busy)
                            .on_press(act(cx, |this, _, cx| {
                                this.read_account(Request::Payment, cx)
                            })),
                    ),
                ))
            }
        }
        if let Some(devices) = &s.devices {
            for (i, d) in devices.iter().enumerate() {
                let mut device = SettingRow::new(("device", i), d.name.clone());
                if d.current {
                    device = device.about(self.tr("This device"))
                } else {
                    let id = d.id.clone();
                    device = device.about(self.tr("Signed in")).control(
                        Button::new(("revoke", i), "Sign out…")
                            .disabled(busy)
                            .on_press(act(cx, move |this, w, cx| {
                                let id = id.clone();
                                this.confirm_change(
                                    w,
                                    "Sign out on this device remotely?".into(),
                                    "Sign out",
                                    move |this, cx| this.read_account(Request::Revoke(id), cx),
                                    cx,
                                )
                            })),
                    );
                }
                rows.push(row("devices sessions signed in sign out", device))
            }
        } else {
            rows.push(row(
                "devices sessions",
                SettingRow::new("devices", "Devices")
                    .about("Couldn’t read your devices. Try refreshing."),
            ))
        }
        rows.push(row(
            "sign out log out",
            SettingRow::new("sign-out", "Sign out on this computer")
                .about("This signs out all profiles here.")
                .control(
                    Button::new("end-session", "Sign out…")
                        .disabled(busy)
                        .on_press(act(cx, |this, w, cx| {
                            this.confirm_change(
                                w,
                                "Sign out of Zephium on this computer?".into(),
                                "Sign out",
                                |this, cx| this.read_account(Request::SignOut, cx),
                                cx,
                            )
                        })),
                ),
        ));
        let deletion = (s.id.clone(), s.email.clone());
        rows.push(row(
            "delete account remove",
            SettingRow::new("account-removal", self.tr("Delete account"))
                .about("Permanently remove your account and its data from Zephium.")
                .control(
                    Button::new("delete-account", "Delete account…")
                        .disabled(busy)
                        .on_press(act(cx, move |this, w, cx| {
                            this.account_form(Some(deletion.clone()), None, w, cx)
                        })),
                ),
        ));
        rows
    }

    pub(super) fn model_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let state = &self.everyday.settings.account;
        let selected = self.word(P::AnswerModel, "");
        let mut options = vec![("Zephium’s choice".into(), V::Text(String::new()))];
        if state.provider.is_some() || selected == OWN {
            options.push(("My provider".into(), V::Text(OWN.into())));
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
                    state
                        .provider
                        .clone()
                        .unwrap_or_else(|| "Check your key in Connections.".into())
                } else {
                    "Used for new runs.".into()
                },
                options,
                chosen,
                cx,
            ),
        )];
        if self.store.link.persistent() {
            let mut controls = div().flex().flex_wrap().gap(space::s8());
            controls = controls
                .child(
                    Button::new(
                        "read-models",
                        if state.needs_login {
                            "Sign in"
                        } else {
                            "Available models"
                        },
                    )
                    .disabled(state.working.is_some())
                    .on_press(act(cx, |this, w, cx| {
                        if this.everyday.settings.account.needs_login {
                            this.sign_in(w, cx, |this, _, cx| {
                                this.read_account(Request::Models, cx)
                            });
                        } else {
                            this.read_account(Request::Models, cx)
                        }
                    })),
                )
                .child(
                    Button::new("own-provider", "Connect my provider")
                        .on_press(act(cx, |this, w, cx| {
                            this.turn_group(Group::Connections, w, cx)
                        })),
                );
            rows.push(row(
                PROVIDER,
                SettingRow::new("catalog", "Model options")
                    .error(state.message)
                    .under(controls),
            ));
        }
        let levels = state.models.iter().find(|m| m.id == selected);
        if let Some(levels) = levels.map(|m| &m.levels).filter(|l| !l.is_empty()) {
            let mut modes = vec![("Automatic", "auto")];
            modes.extend(levels.iter().map(|l| {
                let id = zephium_host::settings::account::level(*l);
                (crate::shell::field::models::level(id).0, id)
            }));
            let choice = self.word(P::Thinking, "auto");
            rows.push((
                "effort reasoning thinking think harder".into(),
                self.choice(
                    P::Thinking,
                    "Thinking",
                    "More thinking can take longer and use more credits.".into(),
                    modes
                        .iter()
                        .map(|(label, id)| (self.tr(label).into(), V::Text((*id).into())))
                        .collect(),
                    modes
                        .iter()
                        .position(|(_, id)| *id == choice)
                        .unwrap_or_default(),
                    cx,
                ),
            ));
        }
        rows
    }
    /// Whether a model of one's own is connected, so that its page says so.
    pub(super) fn read_provider(&mut self, cx: &mut Context<Self>) {
        if self.store.link.persistent() && self.everyday.settings.account.provider.is_none() {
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

    fn provider_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let mut rows = vec![];
        if self.store.link.persistent() {
            let state = &self.everyday.settings.account;
            let busy = state.key_task.is_some();
            let mut controls = div().flex().flex_wrap().gap(space::s8());
            if let Some([base, model, key]) = &state.fields {
                let (base, model, key) = (base.clone(), model.clone(), key.clone());
                controls = controls
                    .child(TextField::new(&base, "Service address", size::kept() * 2.2))
                    .child(TextField::new(&model, "Model ID", size::kept() * 1.5))
                    .child(TextField::new(&key, "Secret key", size::kept() * 1.5))
                    .child(Button::new("save-provider", "Save and use").on_press(act(
                        cx,
                        move |this, _, cx| match Connection::new(
                            base.read(cx).value().trim().into(),
                            model.read(cx).value().trim().into(),
                            key.read(cx).text().to_string(),
                        ) {
                            Ok(v) => this.edit_provider(Edit::Save(v), cx),
                            Err(message) => this.notice(message, cx),
                        },
                    )))
                    .child(
                        Button::new("cancel-provider", self.tr("Cancel")).on_press(act(
                            cx,
                            |this, _, cx| {
                                this.everyday.settings.account.fields = None;
                                cx.notify()
                            },
                        )),
                    );
            } else {
                controls = controls.child(
                    Button::new(
                        "connect-provider",
                        if state.provider.is_some() {
                            self.tr("Reconnect")
                        } else {
                            "Connect"
                        },
                    )
                    .disabled(busy)
                    .on_press(act(cx, |this, w, cx| {
                        // The address and the model stay; only the key is
                        // never shown again.
                        let known = this.everyday.settings.account.provider.clone();
                        let known = known.unwrap_or_default();
                        let (model, base) = known.split_once(" · ").unwrap_or_default();
                        let fields = [
                            ("https://example.com/v1", base),
                            ("Model ID", model),
                            ("API key", ""),
                        ];
                        this.everyday.settings.account.fields = Some(fields.map(|(hint, now)| {
                            cx.new(|cx| {
                                InputState::new(w, cx)
                                    .placeholder(hint)
                                    .masked(hint == "API key")
                                    .default_value(now.to_owned())
                            })
                        }));
                        cx.notify()
                    })),
                );
                if state.provider.is_some() {
                    controls = controls.child(
                        Button::new("remove-provider", "Remove…")
                            .disabled(busy)
                            .on_press(act(cx, |this, w, cx| {
                                this.confirm_setting(
                                    w,
                                    "Remove this provider and its key from this profile?".into(),
                                    |this, cx| this.edit_provider(Edit::Remove, cx),
                                    cx,
                                )
                            })),
                    );
                }
            }
            let label = state
                .provider
                .clone()
                .unwrap_or_else(|| "Your model provider".into());
            let about="Use a compatible chat service with tool support. Questions and shared page content go directly to it.";
            rows.push(row(
                PROVIDER,
                SettingRow::new("provider", label)
                    .about(about)
                    .under(controls),
            ));
        }
        if !self.store.link.persistent() {
            rows.push(row(
                PROVIDER,
                SettingRow::new("temporary-provider", "Your model provider")
                    .about(
                        "Temporary windows don’t save keys. Choose the model for answers in Agent.",
                    )
                    .control(
                        Button::new("go-model", "Model options")
                            .on_press(act(cx, |this, w, cx| this.turn_group(Group::Agent, w, cx))),
                    ),
            ));
        }
        rows
    }

    fn outside_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let mut rows = vec![];
        if let Some(host) = self.connected.outside.clone() {
            let on = host.enabled();
            let failed = host.failed();
            let about = if failed {
                "Couldn’t start listening."
            } else if on {
                "On. Each agent asks you once before it connects."
            } else {
                "Let agents on this computer ask to work beside you in Zephium."
            };
            rows.push(row(
                "outside local agents connection access reconnect",
                SettingRow::new("outside", "Other agents")
                    .about(about)
                    .control(
                        Button::new(
                            "outside-change",
                            if failed {
                                self.tr("Reconnect")
                            } else if on {
                                self.tr("Turn off")
                            } else {
                                self.tr("Turn on")
                            },
                        )
                        .disabled(self.connected.setting.is_some())
                        .on_press(act(cx, move |this, _, cx| {
                            let host = host.clone();
                            this.connected.setting = Some(cx.spawn(async move |this, cx| {
                                let result = host.enable(failed || !on).await;
                                let _ = this.update(cx, |this, cx| {
                                    this.connected.setting = None;
                                    if result.is_err() {
                                        this.notice("Couldn’t change access.", cx)
                                    }
                                    cx.notify()
                                });
                            }));
                            cx.notify()
                        })),
                    ),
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
                                            "Only let it look"
                                        } else {
                                            "Let it work"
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
                SettingRow::new("local-agents", "Other agents")
                    .about("Other agents connect to your main profile. See who can work there.")
                    .control(
                        Button::new("go-agents", "Review access")
                            .on_press(act(cx, |this, _, cx| {
                                this.show_panel(Some(Panel::Knows), cx)
                            })),
                    ),
            ));
        }
        rows
    }
}
