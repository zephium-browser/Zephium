use super::super::settings_owned::Row;
use super::*;
use zephium_core::product::Scope;
use zephium_host::{
    contract::SkillInfo,
    settings::rules::{Access, Action, Rule, Rules},
};

#[derive(Default)]
pub(super) struct State {
    skills: Option<(Scope, Vec<SkillInfo>)>,
    reading: Option<gpui::Task<()>>,
    problem: Option<&'static str>,
    pub(super) open: bool,
    inside: Option<String>,
    draft: Option<(Scope, [Entity<InputState>; 3])>,
    history: bool,
}
fn row(words: &str, r: SettingRow) -> Row {
    (words.to_owned(), r.into_any_element())
}
const SKILLS: &str = "skills instructions add write import file turn off";
const SITES: &str =
    "sites addresses websites agent access allow block never pages deny domain history";
const ACTIONS: [(Action, &str, &str); 6] = [
    (
        Action::Local,
        "Use controls on a page",
        "The agent can click and fill fields while it works.",
    ),
    (
        Action::Send,
        "Send messages",
        "The agent can send a message once you approve it.",
    ),
    (
        Action::Publish,
        "Publish",
        "The agent can post publicly once you approve it.",
    ),
    (
        Action::Pay,
        "Pay",
        "The agent can complete a payment once you approve it.",
    ),
    (
        Action::Delete,
        "Delete",
        "The agent can delete an item once you approve it.",
    ),
    (
        Action::Irreversible,
        "Other permanent changes",
        "The agent can make a change you can’t undo once you approve it.",
    ),
];
fn name(action: Action) -> &'static str {
    ACTIONS
        .iter()
        .find(|r| r.0 == action)
        .map_or("Action", |r| r.1)
}
impl Shell {
    pub(super) fn read_skills(
        &mut self,
        add: Option<(String, String, String)>,
        cx: &mut Context<Self>,
    ) {
        let scope = self.store.state.canvas.scope;
        let adding = add.is_some();
        let query = self.store.link.edit_skills(add);
        let state = &mut self.everyday.settings.agent;
        state.problem = None;
        let invalid =
            "Use a unique name, a short description and instructions under 4 KB without secrets.";
        state.reading = Some(cx.spawn(async move |this, cx| {
            let result = query.await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.everyday.settings.agent;
                state.reading = None;
                if this.store.state.canvas.scope == scope && !this.store.link.private {
                    match result {
                        Ok(list) => {
                            state.skills = Some((scope, list));
                            if adding {
                                state.draft = None;
                                state.open = true;
                            }
                        }
                        Err(_) => {
                            state.problem = Some(if adding {
                                invalid
                            } else {
                                "Couldn’t read these skills."
                            })
                        }
                    }
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn skill_form(&mut self, values: [String; 3], w: &mut Window, cx: &mut Context<Self>) {
        let mut values = values.into_iter();
        let fields = ["Name", "When to use it", "Instructions"].map(|hint| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(self.tr(hint))
                    .default_value(values.next().unwrap_or_default())
            })
        });
        self.everyday.settings.agent.draft = Some((self.store.state.canvas.scope, fields));
        cx.notify()
    }
    fn skill_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose skill".into()),
        });
        let scope = self.store.state.canvas.scope;
        let invalid =
            "Use a short text file with the name, description and instructions on separate lines.";
        self.everyday.settings.transfer = Some(cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let skill = cx
                .background_spawn(async move {
                    use std::io::Read;
                    let meta = std::fs::symlink_metadata(&path).ok()?;
                    if !meta.is_file() || meta.len() > 4352 {
                        return None;
                    }
                    let mut words = String::new();
                    std::fs::File::open(path)
                        .ok()?
                        .take(4353)
                        .read_to_string(&mut words)
                        .ok()?;
                    if words.len() > 4352 {
                        return None;
                    }
                    let mut lines = words.splitn(3, '\n');
                    Some([
                        lines.next()?.trim().into(),
                        lines.next()?.trim().into(),
                        lines.next()?.trim().into(),
                    ])
                })
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.store.state.canvas.scope != scope
                    || this.places.open != Some(Panel::Settings)
                {
                    return;
                }
                if let Some(fields) = skill {
                    this.skill_form(fields, w, cx)
                } else {
                    this.notice(invalid, cx)
                }
            });
        }));
    }
    fn skill_rows(&self, rules: &Rules, cx: &Context<Self>) -> Vec<Row> {
        let scope = self.store.state.canvas.scope;
        let state = &self.everyday.settings.agent;
        let mut rows = vec![];
        let skills = state
            .skills
            .as_ref()
            .filter(|(s, _)| *s == scope)
            .map(|(_, list)| list);
        let label = if state.reading.is_some() {
            "Reading…"
        } else if state.open {
            "Hide skills"
        } else {
            "Show skills"
        };
        let header = SettingRow::new("skills", self.tr("Skills"))
            .about("Instructions the agent can use in this space.")
            .error(state.problem)
            .control(
                Button::new("show-skills", label)
                    .disabled(state.reading.is_some())
                    .on_press(act(cx, move |this, _, cx| {
                        let state = &mut this.everyday.settings.agent;
                        state.open = !state.open;
                        if state.open {
                            this.read_skills(None, cx)
                        }
                        cx.notify();
                    })),
            );
        rows.push(row(SKILLS, header));
        if !state.open {
            return rows;
        }
        if let Some((_, [n, h, b])) = state.draft.as_ref().filter(|(s, _)| *s == scope) {
            let fields = div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(TextField::new(n, "Skill name", size::kept() * 2.))
                .child(TextField::new(h, "When to use it", size::kept() * 2.5))
                .child(TextField::new(b, "Instructions", size::kept() * 2.5))
                .child(
                    div()
                        .flex()
                        .gap(space::s8())
                        .child(
                            Button::new("keep-skill", "Add to this space")
                                .disabled(state.reading.is_some())
                                .on_press(act(cx, move |this, _, cx| {
                                    if let Some((s, [n, h, b])) =
                                        &this.everyday.settings.agent.draft
                                        && *s == this.store.state.canvas.scope
                                    {
                                        let fields = (
                                            n.read(cx).value().trim().into(),
                                            h.read(cx).value().trim().into(),
                                            b.read(cx).value().trim().into(),
                                        );
                                        this.read_skills(Some(fields), cx)
                                    }
                                })),
                        )
                        .child(Button::new("cancel-skill", self.tr("Cancel")).on_press(act(
                            cx,
                            |this, _, cx| {
                                this.everyday.settings.agent.draft = None;
                                cx.notify()
                            },
                        ))),
                );
            rows.push(row(
                SKILLS,
                SettingRow::new("write-skill", self.tr("New skill"))
                    .about(
                        "Review the instructions before adding them. Leave out keys and passwords.",
                    )
                    .under(fields),
            ));
        } else {
            let add = div()
                .flex()
                .flex_wrap()
                .gap(space::s8())
                .child(
                    Button::new("write", "Write").on_press(act(cx, |this, w, cx| {
                        this.skill_form(Default::default(), w, cx)
                    })),
                )
                .child(
                    Button::new("import-skill", "From file…").on_press(act(cx, Self::skill_file)),
                );
            let row_title=SettingRow::new("add-skill","Add a skill")
                .about("In a text file, put the name first, a description on the next line and instructions below.")
                .under(add);
            rows.push(row(SKILLS, row_title));
        }
        for (i, s) in skills.into_iter().flatten().enumerate() {
            let name = s.name.clone();
            let inside = state.inside.as_ref() == Some(&name);
            let enabled = rules.skill(&name);
            let toggle = self.rule_switch(
                ("skill-enabled", i),
                &name,
                Rule::Skill(name.clone()),
                enabled,
                cx,
            );
            let buttons = div()
                .flex()
                .items_center()
                .gap(space::s8())
                .child(
                    Button::new(
                        ("inspect-skill", i),
                        if inside { "Close" } else { "Look inside" },
                    )
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.everyday.settings.agent.inside = (!inside).then(|| name.clone());
                        cx.notify()
                    })),
                )
                .child(toggle);
            let mut r = SettingRow::new(("skill", i), s.name.clone())
                .about(s.hint.clone())
                .control(buttons);
            if inside {
                r = r.under(div().step(text::body()).child(s.body.clone()))
            }
            rows.push(row(&format!("skills {} {}", s.name, s.hint), r));
        }
        rows
    }
    fn rule_switch(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        rule: Rule,
        on: bool,
        cx: &Context<Self>,
    ) -> Switch {
        let weak = cx.weak_entity();
        Switch::new(id, label.to_owned(), on).on_change(move |on, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.rule(
                    rule.clone(),
                    Some(if on { Access::Allow } else { Access::Never }),
                    cx,
                )
            });
        })
    }
    fn rule(&mut self, rule: Rule, value: Option<Access>, cx: &mut Context<Self>) {
        self.browse(Ask::Set(SettingChange::Rule(rule, value)), cx)
    }
    fn change_access(
        &mut self,
        rule: Rule,
        current: Option<Access>,
        value: Option<Access>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let loosens = value == Some(Access::Allow)
            || current == Some(Access::Never) && value != Some(Access::Never);
        if !loosens {
            self.rule(rule, value, cx);
            return;
        }
        let message = match &rule {
            Rule::OtherSites => {
                "The agent can read public pages on any site you haven’t blocked.".into()
            }
            Rule::Site(site) if value.is_none() => {
                format!("The agent can read {site} if your remaining rules allow it.")
            }
            Rule::Site(site) => {
                if !url::Url::parse(&format!("https://{site}/"))
                    .is_ok_and(|u| zephium_host::cards::runs::public_page(&u))
                {
                    self.notice("The agent can’t use this site.", cx);
                    return;
                }
                format!(
                    "The agent can read public pages on {site} unless another rule blocks them."
                )
            }
            Rule::Action(Action::Local) if value == Some(Access::Allow) => {
                "The agent can click and fill fields without asking.".into()
            }
            Rule::Action(Action::Local) => {
                "The agent can click and fill fields once you approve.".into()
            }
            Rule::Action(action) => {
                let Some((_, _, message)) = ACTIONS.iter().find(|r| r.0 == *action) else {
                    return;
                };
                (*message).to_owned()
            }
            _ => return,
        };
        let label = if value.is_none() {
            "Remove rule"
        } else {
            self.tr("Allow")
        };
        self.confirm_change(
            w,
            message,
            label,
            move |this, cx| this.rule(rule, value, cx),
            cx,
        )
    }
    fn rule_picker(
        &self,
        index: usize,
        rule: Rule,
        current: Access,
        cx: &Context<Self>,
    ) -> AnyElement {
        let choices = [
            Some(Access::Allow),
            Some(Access::Ask),
            Some(Access::Never),
            None,
        ];
        let mut items = Vec::new();
        for (i, value) in choices.into_iter().enumerate() {
            match (&rule, value) {
                (Rule::Site(_) | Rule::OtherSites, Some(Access::Ask))
                | (Rule::Action(_) | Rule::OtherSites, None) => continue,
                (Rule::Action(a), Some(Access::Allow)) if *a != Action::Local => continue,
                _ => {}
            }
            let label = match (&rule, value) {
                (Rule::Site(_), Some(Access::Allow)) => "Allow",
                (_, Some(v)) => v.label(),
                _ => "Remove rule",
            };
            let rule = rule.clone();
            let item = MenuItem::new(("rule-option", index * 4 + i), self.tr(label)).on_press(act(
                cx,
                move |this, w, cx| {
                    if value != Some(current) {
                        this.change_access(rule.clone(), Some(current), value, w, cx)
                    }
                },
            ));
            items.push(if value == Some(current) {
                item.ticked()
            } else {
                item
            })
        }
        let label = if matches!(rule, Rule::Site(_)) && current == Access::Allow {
            "Allow"
        } else {
            current.label()
        };
        let label = self.tr(label);
        Opens::new(
            ("rule", index),
            move |open, press| {
                MenuButton::new(("rule-choice", index), label)
                    .open(open)
                    .on_press(move |w, cx| press(w, cx))
            },
            Body::Menu(Menu::new(("rule-menu", index), size::kept() * 1.7).group(items)),
        )
        .anchor(gpui::Anchor::TopRight)
        .into_any_element()
    }
    pub(super) fn access_rows(
        &mut self,
        headings: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Row> {
        let rules = self.store.state.settings.value.rules();
        let mut general = self.agent_rows(cx).into_iter();
        let mut rows: Vec<Row> = general.next().into_iter().collect();
        let section = |rows: &mut Vec<Row>, id: &'static str, title: &'static str| {
            if headings {
                rows.push((
                    String::new(),
                    GroupHead::new(id, title, 0).into_any_element(),
                ))
            }
        };
        section(&mut rows, "agent-answers", "Answers");
        rows.extend(self.model_rows(cx));
        rows.extend(self.skill_rows(&rules, cx));
        section(&mut rows, "agent-voice", "Voice");
        rows.extend(self.voice_rows(cx));
        section(&mut rows, "agent-actions", "What it may do");
        for (i, (a, label, _)) in ACTIONS.iter().copied().enumerate() {
            rows.push(row(
                &format!("agent permissions actions ask never without asking rules {label}"),
                SettingRow::new(("action", i), label).control(self.rule_picker(
                    i,
                    Rule::Action(a),
                    rules.action(a),
                    cx,
                )),
            ));
        }
        let other = if rules.other_sites() {
            Access::Allow
        } else {
            Access::Never
        };
        rows.push(row(
            SITES,
            SettingRow::new("other-sites", "Read unlisted sites")
                .about("Choose Never to limit the agent to sites you allow below.")
                .control(self.rule_picker(ACTIONS.len() + 64, Rule::OtherSites, other, cx)),
        ));
        let input = self.typed(
            "agent-site",
            "example.com",
            String::new(),
            |_, _, _| false,
            w,
            cx,
        );
        let mut controls = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&input, "Site", size::kept() * 1.65));
        for (label, value) in [("Never", Access::Never), ("Allow", Access::Allow)] {
            let input = input.clone();
            controls = controls.child(Button::new(label, self.tr(label)).on_press(act(
                cx,
                move |this, w, cx| {
                    let words = input.read(cx).value();
                    let site = zephium_core::time::normalize_site(&words)
                        .filter(|_| !words.contains(['/', ':', '?', '#', '@', '\\']));
                    let Some(site) = site else {
                        this.notice("Write a site like example.com.", cx);
                        return;
                    };
                    this.change_access(Rule::Site(site), None, Some(value), w, cx)
                },
            )));
        }
        rows.push(row(
            SITES,
            SettingRow::new("agent-access", "Sites the agent can use")
                .about("Rules cover subdomains. A block always wins. Sensitive pages stay private.")
                .under(controls),
        ));
        for (i, (site, value)) in rules.sites.iter().enumerate() {
            rows.push(row(
                SITES,
                SettingRow::new(("site-rule", i), site.clone()).control(self.rule_picker(
                    ACTIONS.len() + i,
                    Rule::Site(site.clone()),
                    *value,
                    cx,
                )),
            ));
        }
        let show = self.everyday.settings.agent.history;
        let mut history = SettingRow::new("rule-history", "Rule history")
            .about("The last 64 changes in this profile.")
            .control(
                Button::new(
                    "history-rules",
                    if show {
                        self.tr("Hide")
                    } else {
                        self.tr("Show")
                    },
                )
                .on_press(act(cx, move |this, _, cx| {
                    this.everyday.settings.agent.history = !show;
                    cx.notify()
                })),
            );
        if show {
            let mut list = div().flex().flex_col().gap(space::s8());
            if rules.history.is_empty() {
                list = list.child("No changes yet.")
            }
            for change in &rules.history {
                let key = match &change.rule {
                    Rule::Site(site) => site,
                    Rule::Action(a) => name(*a),
                    Rule::OtherSites => "Unlisted sites",
                    _ => continue,
                };
                let date = jiff::Timestamp::from_second(change.at as i64)
                    .map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string())
                    .unwrap_or_default();
                let value = change.value.map_or("Removed", Access::label);
                list = list.child(
                    div()
                        .step(text::small())
                        .child(format!("{date} · {key} · {value}")),
                );
            }
            history = history.under(list)
        }
        rows.push(row("history permissions rules sites changes", history));
        section(&mut rows, "agent-memory", self.tr("Memory"));
        rows.push(row(
            "memory off remember forget facts",
            SettingRow::new("use-memory", "Use memories")
                .about("Use saved facts in new answers. Turning this off keeps your memories.")
                .control(self.rule_switch(
                    "use-memories",
                    "Use memories",
                    Rule::Memory,
                    rules.memory(),
                    cx,
                )),
        ));
        rows.push(self.memory_row(w, cx));
        rows.extend(general);
        rows
    }
}
