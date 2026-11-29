use super::*;
use crate::tasks::{AgentProviderKind, RepeatFrom, RepeatUnit, TaskRefusal};
fn date(s: &str) -> Date {
    s.parse().unwrap()
}
fn read(s: &str) -> CaptureReading {
    parse(
        s,
        date("2026-12-02"),
        0,
        &CaptureContext::default(),
        &CaptureCatalog::default(),
    )
    .unwrap()
}
#[test]
fn grammar_vocabulary_and_wall_clock() {
    let mut samples = vec![];
    let today = date("2026-12-02"); // Wednesday
    let mut check = |suffix: &str, wanted: Date, clock: Option<&str>| {
        let input = format!("Plan {suffix}");
        let start = std::time::Instant::now();
        let r = parse(
            &input,
            today,
            0,
            &CaptureContext::default(),
            &CaptureCatalog::default(),
        )
        .unwrap();
        samples.push(start.elapsed());
        assert_eq!(
            (r.title.as_str(), r.date, r.time.as_deref()),
            ("Plan", Some(wanted), clock),
            "{input}"
        );
    };
    for (p, delta) in [
        ("today", 0),
        ("tomorrow", 1),
        ("tmr", 1),
        ("tmrw", 1),
        ("next week", 5),
        ("this weekend", 3),
        ("next weekend", 3),
        ("in 3 days", 3),
        ("in 2 weeks", 14),
    ] {
        check(p, today.add_days(delta).unwrap(), None)
    }
    check("tonight", today, Some("20:00"));
    check("in 2 months", date("2027-02-02"), None);
    for (index, names) in [
        "monday mon",
        "tuesday tue tues",
        "wednesday wed weds",
        "thursday thu thur thurs",
        "friday fri",
        "saturday sat",
        "sunday sun",
    ]
    .iter()
    .enumerate()
    {
        for name in names.split_whitespace() {
            let d = today
                .add_days((index as i32 - 3).rem_euclid(7) + 1)
                .unwrap();
            check(name, d, None);
            check(
                &format!("next {name}"),
                today.add_days(5 + index as i32).unwrap(),
                None,
            );
            check(&format!("{name} at 9"), d, Some("09:00"));
            check(&format!("9pm on {name}"), d, Some("21:00"))
        }
    }
    for (index, names) in [
        "january jan",
        "february feb",
        "march mar",
        "april apr",
        "may",
        "june jun",
        "july jul",
        "august aug",
        "september sept sep",
        "october oct",
        "november nov",
        "december dec",
    ]
    .iter()
    .enumerate()
    {
        let month = index as u8 + 1;
        let wanted = Date::new(if month == 12 { 2026 } else { 2027 }, month, 14).unwrap();
        for name in names.split_whitespace() {
            check(&format!("{name} 14"), wanted, None);
            check(&format!("14th {name}"), wanted, None);
            check(&format!("{name}. 14th at noon"), wanted, Some("12:00"))
        }
    }
    for h in 0..24 {
        let t = format!("{h:02}:30");
        check(
            &format!("tomorrow {h}:30"),
            today.add_days(1).unwrap(),
            Some(&t),
        )
    }
    for (p, t) in [
        ("at 9", "09:00"),
        ("9am", "09:00"),
        ("12 am", "00:00"),
        ("12 PM", "12:00"),
        ("at 9:30", "09:30"),
        ("noon", "12:00"),
        ("midday", "12:00"),
        ("midnight", "00:00"),
    ] {
        check(p, today, Some(t))
    }
    check("by 2028-02-29", date("2028-02-29"), None);
    assert!(samples.len() >= 150);
    samples.sort_unstable();
    eprintln!(
        "{} grammar cases, parser p95 {:?}, maximum {:?}",
        samples.len(),
        samples[samples.len() * 95 / 100],
        samples.last().unwrap()
    );
}
#[test]
fn recurrence_vocabulary() {
    for (unit, words) in [
        (RepeatUnit::Day, "day daily days"),
        (RepeatUnit::Week, "week weekly weeks"),
        (RepeatUnit::Month, "month monthly months"),
        (RepeatUnit::Year, "year yearly years"),
    ] {
        let mut words = words.split_whitespace();
        let singular = words.next().unwrap();
        let alias = words.next().unwrap();
        let plural = words.next().unwrap();
        for (s, n) in [
            (format!("every {singular}"), 1),
            (alias.into(), 1),
            (format!("every 3 {plural}"), 3),
        ] {
            let r = read(&format!("Task {s} at noon until 2028-02-29 after done"));
            let rep = r.repeat.unwrap();
            assert_eq!(
                (
                    r.title.as_str(),
                    r.time.as_deref(),
                    rep.unit,
                    rep.every,
                    rep.from,
                    rep.until
                ),
                (
                    "Task",
                    Some("12:00"),
                    unit,
                    n,
                    RepeatFrom::Completion,
                    Some(date("2028-02-29"))
                )
            );
        }
    }
    for (rule, mask) in [
        ("every weekday", 31),
        ("every mon, wed, fri", 21),
        ("every monday,friday", 17),
    ] {
        assert_eq!(read(&format!("Task {rule}")).repeat.unwrap().weekdays, mask)
    }
    for rule in ["every 31st", "every month on the 31st"] {
        let r = read(&format!("Pay {rule}"));
        assert_eq!(r.repeat.unwrap().month_day, Some(31));
        assert_eq!(r.date, Some(date("2026-12-31")))
    }
}
#[test]
fn literal_ambiguous_invalid_and_injected_dates() {
    for title in [
        "Meet the Friday team",
        "tomorrow",
        "on Friday",
        "Meet \"Friday\"",
        "Plan Feb 30",
        "Plan 2027-02-29",
        "Plan at 25:00",
        "Plan 0pm",
        "Meet market 5",
        "Use #unknown @nobody",
        "Pay every 366 days",
    ] {
        let r = read(title);
        assert_eq!(r.title, title);
        assert!(r.date.is_none(), "{title}")
    }
    assert_eq!(read("Plan 29 Feb").date, Some(date("2028-02-29")));
    for invalid in [" ", "\0hello", &"a".repeat(2001)] {
        assert_eq!(
            parse(
                invalid,
                date("2026-12-02"),
                1,
                &Default::default(),
                &Default::default()
            ),
            Err(TaskRefusal::Invalid)
        )
    }
    assert_eq!(
        read("Call tomorrow\nsecond line\nthird line").notes,
        "second line\nthird line"
    );
    let p = |d, instant| {
        parse(
            "Go tomorrow",
            date(d),
            instant,
            &CaptureContext::default(),
            &CaptureCatalog::default(),
        )
        .unwrap()
        .date
    };
    assert_eq!(p("2028-02-28", 0), p("2028-02-28", i64::MAX));
    assert_eq!(p("2027-02-28", 0), Some(date("2027-03-01")));
}
#[test]
fn tokens_match_home_and_owner_in_original_utf16() {
    let a = SpaceId::from(1);
    let p = ProjectId::from(3);
    let catalog = CaptureCatalog::new(
        vec![
            HomeCandidate::Area {
                id: a,
                label: "Crème Brûlée".into(),
            },
            HomeCandidate::Area {
                id: 2.into(),
                label: "Creative".into(),
            },
            HomeCandidate::Project {
                id: p,
                area: a,
                label: "Été".into(),
            },
        ],
        Default::default(),
        vec!["mistral".into()],
    );
    let read = |s: &str| parse(s, date("2026-01-01"), 0, &Default::default(), &catalog).unwrap();
    for sigil in [
        "#\"Creme brulee\"",
        "#creme-brulee",
        "#creme_brulee",
        "#Cre\u{300}me",
    ] {
        let r = read(&format!("🪐中文 {sigil} @me call @codex !urgent tomorrow"));
        assert_eq!(
            (r.title.as_str(), r.area, r.owner, r.priority),
            (
                "🪐中文 call",
                Some(a),
                TaskOwner::Both,
                TaskPriority::Urgent
            )
        );
        assert_eq!(r.spans[0].start_utf16, 5);
        assert_eq!(
            r.spans[0].end_utf16,
            5 + sigil.encode_utf16().count() as u16
        );
    }
    let r = read("Go #cr");
    assert_eq!(r.ambiguities[0].candidates.len(), 2);
    assert_eq!(r.title, "Go #cr");
    assert!(r.area.is_none());
    for h in ["#ete", "#creme/et"] {
        let r = read(&format!("Go {h}"));
        assert_eq!((r.area, r.project), (Some(a), Some(p)))
    }
    assert_eq!(read("Go @agent").agent, Some(CaptureAgent::NeedsAgent));
    for (name, k, id) in [
        ("gemini", AgentProviderKind::Acp, Some("gemini")),
        ("mistral", AgentProviderKind::Acp, Some("mistral")),
        ("claude", AgentProviderKind::Claude, None),
    ] {
        let r = read(&format!("Go @{name}"));
        let Some(CaptureAgent::Selected(agent)) = r.agent else {
            panic!()
        };
        assert_eq!((agent.provider, agent.acp_agent.as_deref()), (k, id))
    }
    for (sigil, priority) in [
        ("!1", TaskPriority::Urgent),
        ("!2", TaskPriority::High),
        ("!3", TaskPriority::Medium),
        ("!4", TaskPriority::Low),
        ("!high", TaskPriority::High),
        ("!medium", TaskPriority::Medium),
        ("!low", TaskPriority::Low),
    ] {
        assert_eq!(read(&format!("Go {sigil}")).priority, priority)
    }
    assert_eq!(read("Keep \"#ete @codex tomorrow\"").owner, TaskOwner::You);
}
#[test]
fn extracts_only_list_items_outside_fences() {
    let markdown="intro\n- [ ] one\n   * two\n  1. three\n- one\n- [ ]\n````rs\n- code\n```\n- still code\n````\n~~~\n- code\n~~~\n* four";
    assert_eq!(extract_items(markdown), ["one", "two", "three", "four"]);
    let mut s = format!("* {}\n", "界".repeat(201));
    for i in 0..25 {
        s.push_str(&format!("- {i}\n"))
    }
    let items = extract_items(&s);
    assert_eq!(items.len(), 20);
    assert_eq!(items[0].chars().count(), 200);
    assert_eq!(items[19], "18")
}

#[test]
fn editing_spans_cover_phrases_and_capture_preserves_context() {
    let ctx = CaptureContext {
        area: Some(1.into()),
        selection: Some("one\ntwo".into()),
        ..Default::default()
    };
    let result = parse(
        "Call next week at 9\nmy notes",
        date("2026-12-02"),
        123,
        &ctx,
        &Default::default(),
    )
    .unwrap();
    assert_eq!(
        result.spans,
        [
            CaptureSpan {
                start_utf16: 5,
                end_utf16: 14,
                kind: SpanKind::Date
            },
            CaptureSpan {
                start_utf16: 15,
                end_utf16: 19,
                kind: SpanKind::Time
            }
        ]
    );
    let draft = result.into_draft(&ctx).unwrap();
    assert!(
        matches!(draft.content,crate::resources::ResourceContent::Task{description,status:crate::tasks::TaskState::Ready,origin:crate::tasks::TaskOrigin::Capture,..} if description=="my notes\n\n> one\n> two")
    );
    let unknown = read("Do @agent");
    assert_eq!(
        unknown.into_draft(&Default::default()),
        Err(TaskRefusal::NeedsAgent)
    );
    let punctuation = read("Do @me,next");
    assert_eq!(punctuation.title, "Do,next");
    assert_eq!(punctuation.spans[0].end_utf16, 6);
}

#[test]
fn ignores_indented_code_but_keeps_nested_list_items() {
    let md="    - source code\n\n- parent\n    * nested\n\n          - nested code\n\nprose\n    * code again";
    assert_eq!(extract_items(md), ["parent", "nested"]);
}
