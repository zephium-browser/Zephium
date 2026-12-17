use super::*;
use crate::tasks::{AgentLabel, AgentProviderKind, Date};
fn today() -> Date {
    "2026-12-02".parse().unwrap()
}
fn option(id: &str, label: OptionLabel, class: AnswerClass, effect: InboxEffect) -> InboxOption {
    InboxOption {
        id: id.into(),
        label,
        tone: Tone::Neutral,
        class,
        once: true,
        effect,
    }
}
fn item(n: u128, title: &str) -> InboxItem {
    let allow = option(
        "once",
        OptionLabel::Confirm,
        AnswerClass::Affirm,
        InboxEffect::ControlConfirm {
            id: n.to_string(),
            allow: true,
        },
    );
    let deny = option(
        "deny",
        OptionLabel::Deny,
        AnswerClass::Negate,
        InboxEffect::ControlConfirm {
            id: n.to_string(),
            allow: false,
        },
    );
    InboxItem {
        id: InboxId::Live(format!("control:{n}")),
        generation: "g1".into(),
        body: InboxDraft {
            reason: None,
            kind: InboxKind::NeedsYou,
            source: InboxSource::Control {
                client: "Tool".into(),
            },
            area: None,
            area_name: None,
            task: None,
            task_title: None,
            title: title.into(),
            detail: String::new(),
            untrusted: true,
            danger: false,
            options: vec![allow, deny],
            recommendation: None,
            group: None,
            created_at: n as i64,
            expires_at: None,
        },
    }
}
#[test]
fn preview_resolves_words_ordinals_and_classes_in_scope() {
    let items = [
        item(1, "Review pull"),
        item(2, "Sponsor mail"),
        item(3, "Send draft"),
    ];
    for verb in [
        "yes", "y", "ok", "okay", "sure", "approve", "allow", "accept", "go ahead",
    ] {
        let p = batch::parse(
            &format!("{verb}, to all except the sponsor one!"),
            &items,
            today(),
        )
        .unwrap();
        assert_eq!(p.apply.len(), 2);
        assert!(p.apply.iter().all(|(_, id)| id == "once"));
        assert_eq!(p.leave, [items[1].id.clone()]);
    }
    for verb in ["no", "n", "deny", "decline", "reject", "skip"] {
        let p = batch::parse(&format!("{verb} to the second"), &items, today()).unwrap();
        assert_eq!(p.apply, [(items[1].id.clone(), "deny".into())])
    }
    for except in ["except", "but", "apart from", "other than", "not"] {
        let p = batch::parse(
            &format!("YES FOR THE REST {except} 1st, and the last"),
            &items,
            today(),
        )
        .unwrap();
        assert_eq!(p.apply, [(items[1].id.clone(), "once".into())])
    }
    let mut items = items;
    items[0].body.area_name = Some("Crème brûlée".into());
    assert_eq!(
        batch::parse("yes except creme brulee", &items, today())
            .unwrap()
            .leave,
        [items[0].id.clone()]
    );
    items[2].body.task_title = Some("The sponsor".into());
    assert!(
        matches!(batch::parse("yes except sponsor",&items,today()),Err(batch::BatchRefusal::Ambiguous{candidates,..}) if candidates.len()==2)
    );
    assert!(matches!(
        batch::parse("yes except other", &items, today()),
        Err(batch::BatchRefusal::NoMatch { .. })
    ));
}
#[test]
fn preview_refuses_malformed_and_refuses_batch_escalation() {
    let mut i = item(1, "Pair");
    let mut always = i.options[0].clone();
    always.once = false;
    always.id = "always".into();
    always.label = OptionLabel::AllowAlways;
    i.body.options.insert(0, always);
    assert_eq!(
        batch::parse("yes", std::slice::from_ref(&i), today())
            .unwrap()
            .apply[0]
            .1,
        "once"
    );
    assert_eq!(
        batch::resolve(&i, "g1", "always", 3),
        Err(AnswerRefusal::Invalid)
    );
    assert_eq!(
        batch::resolve(&i, "old", "once", 3),
        Err(AnswerRefusal::Stale)
    );
    i.body.danger = true;
    assert!(batch::parse("yes", std::slice::from_ref(&i), today())
        .unwrap()
        .apply
        .is_empty());
    assert_eq!(
        batch::resolve(&i, "g1", "once", 3),
        Err(AnswerRefusal::Invalid)
    );
    i.body.danger = false;
    i.body.options[1].tone = Tone::Danger;
    assert!(batch::parse("yes", std::slice::from_ref(&i), today())
        .unwrap()
        .apply
        .is_empty());
    i.body.expires_at = Some(5);
    assert_eq!(i.option("g1", "once", 5), Err(AnswerRefusal::Stale));
    for s in [
        "",
        "🪐",
        "نعم",
        "yes except",
        "yes or no",
        "yes all except ,",
        "yes except 2",
        "yes\0",
        &"x".repeat(501),
    ] {
        assert_eq!(
            batch::parse(s, std::slice::from_ref(&i), today()),
            Err(batch::BatchRefusal::Invalid),
            "{s}"
        )
    }
    assert_eq!(
        batch::parse("yes", &vec![i; 101], today()),
        Err(batch::BatchRefusal::Invalid)
    );
}
#[test]
fn schedule_done_dismiss_and_no_option() {
    let mut capture = item(1, "Buy milk");
    capture.body.kind = InboxKind::Capture;
    capture.body.options = vec![
        option(
            "schedule",
            OptionLabel::Schedule,
            AnswerClass::Neutral,
            InboxEffect::Schedule { date: None },
        ),
        option(
            "done",
            OptionLabel::Done,
            AnswerClass::Affirm,
            InboxEffect::TaskDone { task: 1.into() },
        ),
        option(
            "dismiss",
            OptionLabel::Dismiss,
            AnswerClass::Neutral,
            InboxEffect::Dismiss,
        ),
    ];
    for (s, id, d) in [
        ("later", "schedule", today().add_days(1)),
        ("in 3 days", "schedule", today().add_days(3)),
        ("done", "done", None),
        ("dismiss", "dismiss", None),
    ] {
        let p = batch::parse(s, std::slice::from_ref(&capture), today()).unwrap();
        assert_eq!((p.apply[0].1.as_str(), p.schedule), (id, d))
    }
    capture.body.kind = InboxKind::Update;
    assert_eq!(
        batch::parse("later", &[capture], today())
            .unwrap()
            .separately[0]
            .1,
        batch::SeparateReason::NoOption
    )
}
#[test]
fn grouping_uses_source_window_expiry_and_section_order() {
    let mut a = item(1, "first");
    let mut b = item(2, "second");
    b.body.expires_at = Some(20);
    let mut expired = item(3, "expired");
    expired.body.expires_at = Some(5);
    let mut results = vec![];
    for n in [5, 6, 3_600_006] {
        let mut r = item(n, "finished");
        r.body.kind = InboxKind::Result;
        r.body.source = InboxSource::Agent {
            session: n.to_string(),
            provider: AgentLabel {
                kind: AgentProviderKind::Codex,
                label: "Codex".into(),
                acp_agent: None,
            },
        };
        results.push(r)
    }
    let mut capture = item(7, "capture");
    capture.body.kind = InboxKind::Capture;
    let mut other = capture.clone();
    other.id = InboxId::Task(8.into());
    other.body.created_at = 8;
    let mut update = item(9, "PR");
    update.body.kind = InboxKind::Update;
    update.body.source = InboxSource::GitHub {
        repo: "o/r".into(),
        author: Some("Mira".into()),
    };
    update.body.group = Some(GroupKey::Github {
        repo: "o/r".into(),
        author: Some("mira".into()),
        reason: "review".into(),
    });
    let mut near = update.clone();
    near.id = InboxId::Durable(10.into());
    near.body.created_at += 86_400_000;
    a.body.created_at = 0;
    let first = b.id.clone();
    results.extend([other, capture, a, b, update, near, expired]);
    let sections = group::sections(results, 10);
    assert_eq!(
        sections.iter().map(|s| s.kind).collect::<Vec<_>>(),
        [
            InboxKind::NeedsYou,
            InboxKind::Result,
            InboxKind::Update,
            InboxKind::Capture
        ]
    );
    assert_eq!(sections[0].groups[0].members[0].id, first);
    assert_eq!(sections[0].groups[0].members.len(), 2);
    assert_eq!(sections[1].groups.len(), 2);
    assert_eq!(sections[1].groups[0].members.len(), 2);
    assert_eq!(sections[1].groups[1].key, None);
    assert_eq!(sections[2].groups.len(), 1);
    assert_eq!(sections[3].groups.len(), 2);
    assert!(sections[3].groups.iter().all(|g| g.key.is_none()));
}
#[test]
fn bounds_recommendation_and_persistence() {
    let i = item(1, "Approve");
    assert!(i.validate());
    assert!(!i.durable());
    let raw = serde_json::to_value(&i).unwrap();
    assert_eq!(serde_json::from_value::<InboxItem>(raw).unwrap(), i);
    assert!(recommend(
        RecommendationBasis::ControlConfirm { danger: true },
        &i.options,
        ""
    )
    .is_none());
    assert_eq!(
        recommend(
            RecommendationBasis::ControlConfirm { danger: false },
            &i.options,
            ""
        )
        .unwrap()
        .option,
        "once"
    );
    let mut draft = i.body;
    draft.title = "界".repeat(201);
    assert!(!draft.validate());
    draft.title = "x".into();
    draft.options.push(draft.options[0].clone());
    assert!(!draft.validate());
}

#[test]
fn an_answer_remains_bound_to_its_live_request() {
    let mut i = item(1, "Review");
    i.id = InboxId::Live("control:2".into());
    assert_eq!(i.option("g1", "once", 2), Err(AnswerRefusal::Invalid));
    i.id = InboxId::Live("control:1".into());
    i.body.options[0].class = AnswerClass::Neutral;
    assert_eq!(
        batch::resolve(&i, "g1", "once", 2),
        Err(AnswerRefusal::Invalid)
    );
}
