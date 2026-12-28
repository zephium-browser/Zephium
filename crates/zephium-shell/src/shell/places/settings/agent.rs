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
    inside: Option<String>,
    draft: Option<(Scope, [Entity<InputState>; 3])>,
    history: bool,
}
fn row(words: &str, r: SettingRow) -> Row {
    (words.to_owned(), r.into_any_element())
}
const SKILLS: &str = "skills instructions add write import file turn off";
const SITES: &str = "sites addresses websites agent access allow block never pages deny domain";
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
            let row_title = SettingRow::new("add-skill", "Teach it something")
                .about("A skill is a name, when to use it, and what to do. A text file has them in that order, one below the other.")
                .error(state.problem)
                .control(add);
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
    pub(super) fn rules(&self) -> std::sync::Arc<Rules> {
        self.store.state.settings.value.rules()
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
    /// Opens this site as the person from now on, whenever they name it.
    pub(in crate::shell) fn enters_always(&mut self, site: String, cx: &mut Context<Self>) {
        self.rule(Rule::AsMe(site), Some(Access::Allow), cx)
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
    pub(super) fn agent_parts(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let rules = self.rules();
        let mut general = self.agent_rows(cx).into_iter();
        let mut parts = vec![
            self.character_part(w, cx),
            Part::new("", general.next().into_iter().collect()),
        ];
        if !(self.is_on(P::Agents, true) && self.is_on(P::Work, true)) {
            return parts;
        }
        parts.push(Part::new("Answers", self.model_rows(cx)));
        parts.push(Part::new("Voice", self.voice_rows(cx)));
        let may = ACTIONS
            .iter()
            .copied()
            .enumerate()
            .map(|(i, (a, label, _))| {
                row(
                    &format!("agent permissions actions ask never without asking rules {label}"),
                    SettingRow::new(("action", i), label).control(self.rule_picker(
                        i,
                        Rule::Action(a),
                        rules.action(a),
                        cx,
                    )),
                )
            });
        let mut may: Vec<Row> = may.collect();
        may.push(row(
            "cookies refuse reject optional banner consent",
            SettingRow::new("refuse-cookies", "Refuse optional cookies")
                .about("Only on pages it opens for itself. It never accepts any.")
                .control(self.rule_switch(
                    "refuse-cookies-switch",
                    "Refuse optional cookies",
                    Rule::Cookies,
                    rules.refuses_cookies(),
                    cx,
                )),
        ));
        parts.push(Part::new("What it may do", may));
        parts.push(Part::new(
            "Sites it may read",
            self.reading_rows(&rules, cx),
        ));
        parts.push(Part::new("Skills", self.skill_rows(&rules, cx)));
        let mut memory = vec![row(
            "memory off remember forget facts",
            SettingRow::new("use-memory", "Remember things about you")
                .about("Turned off, what it knows stays here and is left out of answers.")
                .control(self.rule_switch(
                    "use-memories",
                    "Remember things about you",
                    Rule::Memory,
                    rules.memory(),
                    cx,
                )),
        )];
        memory.push(self.memory_row(w, cx));
        memory.extend(general);
        parts.push(Part::new("Memory", memory));
        parts
    }

    /// What holds for every site without a rule of its own.
    pub(super) fn other_sites_row(&self, rules: &Rules, cx: &Context<Self>) -> Row {
        let any = rules.other_sites();
        let said = if any {
            "Any public page"
        } else {
            "Only sites you allow"
        };
        let choices = [
            ("Any public page", Access::Allow),
            ("Only sites you allow", Access::Never),
        ]
        .map(|(word, value)| {
            let now = any == (value == Access::Allow);
            let press = act(cx, move |this: &mut Self, w, cx| {
                this.change_access(Rule::OtherSites, None, Some(value), w, cx)
            });
            (word, now, press)
        });
        row(
            SITES,
            SettingRow::new("other-sites", "The agent reads")
                .about("On every site without a rule of its own.")
                .control(choice("other-sites-menu", said, choices.into())),
        )
    }

    pub(super) fn reading_picker(
        &self,
        name: &str,
        now: Option<Access>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let word = |value| match value {
            None => "As every other site",
            Some(Access::Never) => "Never reads it",
            Some(_) => "May read it",
        };
        let choices = [None, Some(Access::Allow), Some(Access::Never)].map(|value| {
            let site = name.to_owned();
            let press = act(cx, move |this: &mut Self, w, cx| {
                if value != now {
                    this.change_access(Rule::Site(site.clone()), now, value, w, cx)
                }
            });
            (word(value), value == now, press)
        });
        choice("site-agent-menu", word(now), choices.into())
    }

    fn reading_rows(&mut self, rules: &Rules, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        rows.push(self.other_sites_row(rules, cx));
        let own = rules.sites.len();
        rows.push(row(
            SITES,
            SettingRow::new("agent-sites", "Settings for one site")
                .about(match own {
                    0 => "Let it read one site, or keep it out of one.".to_owned(),
                    1 => "One site has a rule of its own.".to_owned(),
                    n => format!("{n} sites have a rule of their own."),
                })
                .control(
                    Button::new("agent-sites-open", "Sites…")
                        .on_press(act(cx, |this, window, cx| {
                            this.turn_group(Group::Sites, window, cx)
                        })),
                ),
        ));
        for (i, site) in rules.entered().enumerate() {
            let name = zephium_host::product::site_name(site);
            let gone = Rule::AsMe(site.to_owned());
            rows.push(row(
                &format!("{SITES} signed in as me open {site} {name}"),
                SettingRow::new(("enters", i), format!("Opens {name} as you"))
                    .about(format!(
                        "Without asking, when you name it. It only reads on {site}."
                    ))
                    .control(
                        Button::new(("enters-ask", i), "Ask each time")
                            .on_press(act(cx, move |this, _, cx| {
                                this.rule(gone.clone(), None, cx)
                            })),
                    ),
            ));
        }
        let show = self.everyday.settings.agent.history;
        let mut history = SettingRow::new("rule-history", "Changes to the agent’s rules")
            .about("When each rule was changed, the latest first.")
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
                    Rule::Site(site) | Rule::AsMe(site) => site,
                    Rule::Action(a) => name(*a),
                    Rule::OtherSites => "Every other site",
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
        rows
    }
}
