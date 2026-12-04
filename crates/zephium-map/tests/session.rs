use proptest::prelude::*;
use std::{
    collections::{BTreeSet, VecDeque},
    time::Duration,
};
use url::Url;
use zephium_map::{query::Confidence, robots::RobotsOutcome, session::*, *};
const ENGINE: &str = "https://duckduckgo.com/";
const HOME: &str = "https://acme.com/";
const RESULT: &str =
    "<main><article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article></main>";
const NAV: &str =
    "<title>Acme Workshop</title><nav><a href='/pricing'>Pricing</a><a href='/news'>News</a></nav>";
fn doc(url: &str, markup: &str) -> Doc {
    Doc::from_html(
        &Url::parse(url).unwrap(),
        markup.as_bytes(),
        None,
        DocLimits::SITE_PAGE,
    )
    .unwrap()
}
fn cfg() -> Config {
    Config {
        session_id: 42,
        destinations: false,
        now: 100,
        concurrent: 1,
        host_concurrent: 1,
        ..Default::default()
    }
}
fn response(id: Id, url: &Url, media: &str, body: &str) -> Input {
    Input::Fetch {
        id,
        result: Ok(FetchResult {
            final_url: url.clone(),
            content_type: media.to_string(),
            charset: None,
            bytes: body.as_bytes().to_vec(),
            truncated: false,
        }),
    }
}
fn name(e: &Effect) -> String {
    match e {
        Effect::LoadResults { .. } => "load".into(),
        Effect::Fetch { url, .. } => format!("fetch {}{}", url.host_str().unwrap(), url.path()),
        Effect::Render { .. } => "render".into(),
        Effect::ReadResultsAnonymously { query, .. } => format!("anon {query}"),
        Effect::LookupSite { site, .. } => format!(
            "lookup {}",
            format_args!(
                "{}{}",
                site.host,
                site.tenant.as_deref().unwrap_or_default()
            )
        ),
        Effect::RememberSite { site, .. } => format!(
            "remember {}",
            format_args!(
                "{}{}",
                site.host,
                site.tenant.as_deref().unwrap_or_default()
            )
        ),
        Effect::Emit { event, .. } => match event {
            MapEvent::Destinations { .. } => "destinations",
            MapEvent::Glance { .. } => "glance",
            MapEvent::GlanceFailed { .. } => "glance_failed",
            MapEvent::Kind { kind: _, .. } => "kind",
            MapEvent::FirstLayer { layer: _, .. } => "layer",
            MapEvent::Place { complete: true, .. } => "complete",
            MapEvent::Place { stale: true, .. } => "stale",
            MapEvent::Place { .. } => "place",
            MapEvent::Passages { passages: _, .. } => "passages",
            MapEvent::Compare { rows: _, .. } => "compare",
            MapEvent::End { stats: _, .. } => "done",
            MapEvent::PlaceFailed { .. } => "place_failed",
        }
        .into(),
    }
}
struct Run {
    trace: Vec<String>,
    identified_sections: BTreeSet<String>,
    stats: Stats,
    places: Vec<Place>,
    conf: Vec<Confidence>,
    memo: Option<Vec<u8>>,
    passages: Vec<Vec<String>>,
    held: Option<HeldSite>,
}
fn run(
    c: Config,
    query: &str,
    results: &str,
    mut reply: impl FnMut(&Effect) -> Option<Input>,
) -> Run {
    let (mut session, effects) = Session::start(c, query).unwrap();
    let mut queue: VecDeque<_> = effects.into();
    let mut run = Run {
        trace: Vec::new(),
        identified_sections: BTreeSet::new(),
        stats: Stats::default(),
        places: Vec::new(),
        conf: Vec::new(),
        memo: None,
        passages: Vec::new(),
        held: None,
    };
    let mut ids = BTreeSet::new();
    while let Some(effect) = queue.pop_front() {
        let id = effect.id();
        assert!(ids.insert(id));
        run.trace.push(name(&effect));
        if let Effect::Fetch { id, url, .. } = &effect {
            if session.section_fetch(*id).is_some() {
                run.identified_sections.insert(url.path().to_owned());
            }
        }
        let input = reply(&effect).or_else(|| {
            Some(match &effect {
                Effect::LoadResults { .. } => Input::Results {
                    id,
                    result: Ok(doc(ENGINE, results)),
                },
                Effect::Fetch { url, .. } => match url.path() {
                    "/robots.txt" => Input::Fetch {
                        id,
                        result: Err(Failure::Missing),
                    },
                    "/" => response(id, url, "text/html", NAV),
                    "/pricing" => response(
                        id,
                        url,
                        "text/html",
                        include_str!("fixtures/section-pricing.html"),
                    ),
                    "/news" => response(
                        id,
                        url,
                        "text/html",
                        include_str!("fixtures/section-changes.html"),
                    ),
                    _ => Input::Fetch {
                        id,
                        result: Err(Failure::Missing),
                    },
                },
                Effect::Render { .. } => Input::Render {
                    id,
                    result: Err(Failure::Unavailable),
                },
                Effect::ReadResultsAnonymously { .. } => Input::Results {
                    id,
                    result: Err(Failure::Unavailable),
                },
                Effect::LookupSite { .. } => Input::Cache { id, memo: None },
                _ => return None,
            })
        });
        match effect {
            Effect::Emit {
                event: MapEvent::End { stats: s, .. },
                ..
            } => run.stats = s,
            Effect::Emit {
                event: MapEvent::Place {
                    place, confidence, ..
                },
                ..
            } => {
                run.places.push(place);
                run.conf.push(confidence);
            }
            Effect::Emit {
                event: MapEvent::Passages { passages: p, .. },
                ..
            } => run.passages.push(p.into_iter().map(|p| p.text).collect()),
            Effect::RememberSite { memo, .. } => run.memo = Some(memo),
            _ => {}
        }
        if let Some(input) = input {
            queue.extend(session.handle(input));
        }
    }
    assert_eq!(run.trace.last().unwrap(), "done");
    run.held = run
        .places
        .last()
        .and_then(|place| session.hold_place(0, place.clone()));
    run
}
#[test]
fn engine_only_and_no_site_evidence() {
    for q in ["san francisco time", "pizza near me", "unknown person"] {
        assert_eq!(
            run(cfg(), q, RESULT, |_| None).trace,
            ["kind", "load", "layer", "done"]
        );
    }
    let low = run(
        cfg(),
        "unrelated",
        include_str!("fixtures/heading-sitelinks.html"),
        |_| None,
    );
    assert!(low.conf.iter().all(|c| *c == Confidence::Low) && !low.conf.is_empty());
}

fn asked() -> Config {
    Config {
        sections: Sections::Asked,
        ..cfg()
    }
}

fn section<'a>(place: &'a Place, label: &str) -> &'a Entry {
    place
        .sections
        .iter()
        .find(|entry| entry.label == label)
        .unwrap()
}

fn open(held: HeldSite, label: &str, cfg: Config) -> (Session, Vec<Effect>) {
    let id = section(held.place(), label).id.clone();
    Session::open(cfg, held, 0, id.as_str(), Confidence::High, false)
        .ok()
        .unwrap()
}

fn open_complete(mut session: Session, effects: Vec<Effect>) -> (HeldSite, bool, Stats) {
    let mut events = effects.into_iter();
    let Some(Effect::Emit {
        event:
            MapEvent::Place {
                place,
                slot: 0,
                complete: true,
                ..
            },
        ..
    }) = events.next()
    else {
        panic!("open must emit one complete place");
    };
    let next = events.next().unwrap();
    let (remembered, end) = if matches!(next, Effect::RememberSite { .. }) {
        (true, events.next().unwrap())
    } else {
        (false, next)
    };
    let Effect::Emit {
        event: MapEvent::End {
            outcome: EndOutcome::Done,
            stats,
        },
        ..
    } = end
    else {
        panic!("open must end done");
    };
    assert!(events.next().is_none());
    assert!(session.handle(Input::Cancel).is_empty());
    (session.hold_place(0, place).unwrap(), remembered, stats)
}

fn open_fetch(effects: &[Effect], path: &str) -> (Id, Url) {
    let [Effect::Fetch { id, url, .. }] = effects else {
        panic!("expected one read")
    };
    assert_eq!(url.path(), path);
    (*id, url.clone())
}

#[test]
fn asked_reads_only_focus_and_the_results_section_link() {
    let unfocused = run(asked(), "acme", RESULT, |_| None);
    assert!(!unfocused
        .trace
        .iter()
        .any(|event| event.ends_with("/pricing") || event.ends_with("/news")));
    assert!(unfocused
        .held
        .unwrap()
        .place()
        .sections
        .iter()
        .all(|entry| entry.read.is_none()));

    let focused = run(asked(), "acme pricing", RESULT, |_| None);
    let place = focused.held.as_ref().unwrap().place();
    assert_eq!(section(place, "Pricing").read, Some(ReadState::Read));
    assert_eq!(section(place, "News").read, None);
    assert_eq!(focused.stats.phases[&Phase::Section].started, 1);

    let result = RESULT.replace(
        "https://acme.com/'>Acme workshop",
        "https://acme.com/guide'>Acme Docs",
    );
    let both = run(asked(), "acme docs", &result, |effect| match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
            *id,
            url,
            "text/html",
            "<title>Acme</title><nav><a href='/docs'>Docs</a><a href='/pricing'>Pricing</a></nav>",
        )),
        Effect::Fetch { id, url, .. } if matches!(url.path(), "/docs" | "/guide") => Some(
            response(*id, url, "text/html", "<h2 id='intro'>Introduction</h2>"),
        ),
        _ => None,
    });
    let place = both.held.as_ref().unwrap().place();
    assert_eq!(place.focus.as_ref(), Some(&section(place, "Docs").id));
    assert_eq!(section(place, "Docs").read, Some(ReadState::Read));
    assert!(section(place, "Acme Docs")
        .sources
        .contains(&Source::EngineResult));
    assert_eq!(section(place, "Acme Docs").read, Some(ReadState::Read));
    assert_eq!(section(place, "Pricing").read, None);
    assert_eq!(both.stats.phases[&Phase::Section].started, 2);
}

#[test]
fn eager_capture_identifies_a_read_displaced_from_the_card() {
    let run = run(cfg(), "acme", RESULT, |effect| match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
            *id,
            url,
            "text/html",
            "<nav><a href='/docs'>More</a><a href='/pricing'>Pricing</a></nav>",
        )),
        _ => None,
    });
    assert!(run
        .held
        .unwrap()
        .place()
        .sections
        .iter()
        .all(|e| e.key.as_url().path() != "/docs"));
    assert!(run.identified_sections.contains("/docs"));
}

#[test]
fn open_from_a_fresh_memo_matches_the_eager_section_and_keeps_other_rows() {
    let eager = run(cfg(), "acme", RESULT, |_| None);
    let memo = run(asked(), "acme", RESULT, |_| None).memo.unwrap();
    let cached = run(asked(), "acme", RESULT, |effect| match effect {
        Effect::LookupSite { id, .. } => Some(Input::Cache {
            id: *id,
            memo: Some(memo.clone()),
        }),
        _ => None,
    });
    assert_eq!(cached.stats.fresh_memos, 1);
    assert!(!cached.trace.iter().any(|event| event.starts_with("fetch")));
    let held = cached.held.unwrap();
    let entry_id = section(held.place(), "Pricing").id.clone();
    assert_eq!(held.check_open("unknown"), Err(OpenRefusal::UnknownEntry));
    assert!(matches!(
        Session::open(asked(), held.clone(), 0, "unknown", Confidence::High, false),
        Err(OpenRefusal::UnknownEntry)
    ));
    let news = serde_json::to_vec(section(held.place(), "News")).unwrap();
    let (mut session, effects) = open(held, "Pricing", asked());
    let (id, url) = open_fetch(&effects, "/pricing");
    let effects = session.handle(response(
        id,
        &url,
        "text/html",
        include_str!("fixtures/section-pricing.html"),
    ));
    let (opened, remembered, stats) = open_complete(session, effects);
    assert!(remembered);
    assert_eq!(
        stats.phases.keys().copied().collect::<Vec<_>>(),
        [Phase::Section]
    );
    let pricing = section(opened.place(), "Pricing");
    let eager = section(eager.held.as_ref().unwrap().place(), "Pricing");
    assert_eq!(pricing.id, entry_id);
    assert!(pricing.children == eager.children);
    assert_eq!(pricing.more, eager.more);
    assert_eq!(
        serde_json::to_vec(section(opened.place(), "News")).unwrap(),
        news
    );
    assert_eq!(
        opened.check_open(entry_id.as_str()),
        Err(OpenRefusal::NotOpenable)
    );
    assert_eq!(
        opened.check_open(pricing.children[0].id.as_str()),
        Err(OpenRefusal::NotOpenable)
    );
}

#[test]
fn opening_can_show_children_on_a_card_that_filled_its_discovery_budget() {
    use zephium_map::site::{MAX_CHILDREN, MAX_PLACE_CHILDREN};
    let mut markup = String::from("<nav><a href='/pricing'>Pricing</a><ul>");
    for group in 0..MAX_PLACE_CHILDREN / MAX_CHILDREN {
        markup.push_str(&format!(
            "<li><a href='/group{group}'>Group {group}</a><ul>"
        ));
        for child in 0..MAX_CHILDREN {
            markup.push_str(&format!(
                "<li><a href='/group{group}/{child}'>Child {child}</a></li>"
            ));
        }
        markup.push_str("</ul></li>");
    }
    markup.push_str("</ul></nav>");
    let discovery = run(asked(), "acme", RESULT, |effect| match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => {
            Some(response(*id, url, "text/html", &markup))
        }
        _ => None,
    });
    let held = discovery.held.unwrap();
    let children = |place: &Place| {
        place
            .sections
            .iter()
            .map(|e| e.children.len())
            .sum::<usize>()
    };
    assert_eq!(children(held.place()), MAX_PLACE_CHILDREN);
    let (mut session, effects) = open(held, "Pricing", asked());
    let (id, url) = open_fetch(&effects, "/pricing");
    let effects = session.handle(response(id, &url, "text/html", "<h2 id='plans'>Plans</h2>"));
    let (opened, remembered, _) = open_complete(session, effects);
    assert!(remembered);
    assert_eq!(children(opened.place()), MAX_PLACE_CHILDREN + 1);
    assert_eq!(section(opened.place(), "Pricing").children.len(), 1);
}

#[test]
fn a_held_place_over_the_memo_ceiling_cannot_be_retained() {
    let mut place = run(asked(), "acme", RESULT, |_| None).places.pop().unwrap();
    let (session, _) = Session::start(asked(), "acme").unwrap();
    assert!(session.hold_place(0, place.clone()).is_some());
    place.title = "X".repeat(MAX_MEMO_BYTES);
    assert!(session.hold_place(0, place).is_none());
}

#[test]
fn open_fetches_robots_for_a_new_origin_and_never_retries_its_denial() {
    let held =
        run(asked(), "acme", RESULT, |effect| {
            match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(*id, url, "text/html",
            "<nav><a href='https://docs.acme.com/guide'>Docs</a><a href='/about'>About</a></nav>")),
        _ => None,
    }
        })
        .held
        .unwrap();
    let entry_id = section(held.place(), "Docs").id.clone();
    let (mut session, effects) = open(held, "Docs", asked());
    let (id, url) = open_fetch(&effects, "/robots.txt");
    assert_eq!(url.host_str(), Some("docs.acme.com"));
    let effects = session.handle(response(
        id,
        &url,
        "text/plain",
        "User-agent: *\nDisallow: /guide",
    ));
    let (refused, remembered, stats) = open_complete(session, effects);
    assert!(!remembered);
    assert_eq!(stats.phases[&Phase::Section].started, 0);
    assert_eq!(
        section(refused.place(), "Docs").read,
        Some(ReadState::Refused {
            failure: Failure::Robots
        })
    );
    assert_eq!(
        refused.check_open(entry_id.as_str()),
        Err(OpenRefusal::NotOpenable)
    );
    assert!(matches!(
        Session::open(
            asked(),
            refused,
            0,
            entry_id.as_str(),
            Confidence::High,
            false
        ),
        Err(OpenRefusal::NotOpenable)
    ));
}

#[test]
fn an_open_can_retry_a_transient_section_failure() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    let entry_id = section(held.place(), "Pricing").id.clone();
    let (mut session, effects) = open(held, "Pricing", asked());
    let (id, _) = open_fetch(&effects, "/pricing");
    let effects = session.handle(Input::Fetch {
        id,
        result: Err(Failure::Timeout),
    });
    let (held, remembered, _) = open_complete(session, effects);
    assert!(!remembered);
    assert_eq!(held.check_open(entry_id.as_str()), Ok(()));
    let (_, effects) = open(held, "Pricing", asked());
    open_fetch(&effects, "/pricing");
}

#[test]
fn off_place_redirects_and_other_tenants_do_not_enrich_the_row() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    let tenant = run(asked(), "github",
        "<main><h2><a href='https://github.com/org/first'>GitHub First</a></h2></main>",
        |effect| match effect {
            Effect::Fetch { id, url, .. } if url.path() == "/org/first" => Some(response(*id, url, "text/html",
                "<nav><a href='/org/first/pricing'>Pricing</a><a href='/org/second/news'>News</a></nav>")),
            _ => None,
        }).held.unwrap();
    assert_eq!(
        tenant.check_open(section(tenant.place(), "News").id.as_str()),
        Err(OpenRefusal::NotOpenable)
    );
    for (held, path, landing) in [
        (held, "/pricing", "https://other.example/plans"),
        (
            tenant,
            "/org/first/pricing",
            "https://github.com/org/second/plans",
        ),
    ] {
        let before = section(held.place(), "Pricing").id.clone();
        let (mut session, effects) = open(held, "Pricing", asked());
        let (id, _) = open_fetch(&effects, path);
        let landing = Url::parse(landing).unwrap();
        let effects = session.handle(response(
            id,
            &landing,
            "text/html",
            "<h2 id='bad'>Other place</h2>",
        ));
        let (opened, remembered, _) = open_complete(session, effects);
        let entry = section(opened.place(), "Pricing");
        assert_eq!(entry.id, before);
        assert_eq!(entry.key.as_url(), &landing);
        assert!(entry.off_site && entry.children.is_empty());
        assert_eq!(
            entry.read,
            Some(ReadState::Refused {
                failure: Failure::External
            })
        );
        assert!(!remembered);
    }
}

#[test]
fn open_respects_read_ceilings_media_and_truncation() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    for (config, budget) in [
        (
            Config {
                section_pages: 0,
                ..asked()
            },
            Budget::SectionPages,
        ),
        (
            Config {
                fetches: 0,
                ..asked()
            },
            Budget::Fetches,
        ),
        (
            Config {
                html_bytes: 0,
                ..asked()
            },
            Budget::HtmlBytes,
        ),
        (
            Config {
                timeout: Duration::ZERO,
                ..asked()
            },
            Budget::Timeout,
        ),
    ] {
        let (session, effects) = open(held.clone(), "Pricing", config);
        let (place, _, stats) = open_complete(session, effects);
        assert!(stats.budgets.contains(&budget));
        assert_eq!(
            section(place.place(), "Pricing").read,
            Some(ReadState::Skipped { budget })
        );
        open_fetch(&open(place, "Pricing", asked()).1, "/pricing");
    }
    for (bytes, truncated, media, failure) in [
        (9, false, "text/html", Failure::Limit),
        (8, true, "text/html", Failure::Limit),
        (8, false, "text/plain", Failure::ContentType),
    ] {
        let (mut session, effects) = open(
            held.clone(),
            "Pricing",
            Config {
                html_bytes: 8,
                ..asked()
            },
        );
        let (id, url) = open_fetch(&effects, "/pricing");
        let effects = session.handle(Input::Fetch {
            id,
            result: Ok(FetchResult {
                final_url: url,
                content_type: media.into(),
                charset: None,
                bytes: vec![b'a'; bytes],
                truncated,
            }),
        });
        let (place, remembered, _) = open_complete(session, effects);
        assert_eq!(
            section(place.place(), "Pricing").read,
            Some(ReadState::Refused { failure })
        );
        assert_eq!(place.place().notes.truncated, failure == Failure::Limit);
        assert!(!remembered);
    }
    let (mut session, effects) = open(held, "Pricing", asked());
    assert!(
        matches!(effects.as_slice(), [Effect::Fetch { max_bytes, timeout, .. }]
        if *max_bytes == MAX_HTML_BYTES as u32 && *timeout == FETCH_TIMEOUT)
    );
    let effects = session.handle(Input::Elapsed { time: MAX_ELAPSED });
    let (place, _, stats) = open_complete(session, effects);
    assert!(stats.budgets.contains(&Budget::Elapsed));
    assert_eq!(
        section(place.place(), "Pricing").read,
        Some(ReadState::Refused {
            failure: Failure::Timeout
        })
    );
}

#[test]
fn open_refuses_an_out_of_range_slot() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    let id = section(held.place(), "Pricing").id.clone();
    assert!(Session::open(cfg(), held, 2, id.as_str(), Confidence::High, false).is_err());
}

#[test]
fn a_fresh_asked_memo_is_provisional_for_an_eager_search() {
    let prior = run(asked(), "acme", RESULT, |_| None).memo.unwrap();
    let replay = run(cfg(), "acme", RESULT, |effect| match effect {
        Effect::LookupSite { id, .. } => Some(Input::Cache {
            id: *id,
            memo: Some(prior.clone()),
        }),
        _ => None,
    });
    assert_eq!(replay.stats.fresh_memos, 1);
    assert_eq!(replay.stats.phases[&Phase::Section].started, 2);
}

#[test]
fn a_requested_section_from_an_unfocused_memo_uses_the_fresh_read_plan() {
    let memo = run(asked(), "acme", RESULT, |_| None).memo.unwrap();
    for (section_pages, policy) in [(1, "Allow: /"), (1, "Disallow: /pricing"), (0, "Allow: /")] {
        let search =
            |cached| {
                run(
                    Config {
                        section_pages,
                        ..asked()
                    },
                    "acme pricing",
                    RESULT,
                    |effect| match effect {
                        Effect::LookupSite { id, .. } if cached => Some(Input::Cache {
                            id: *id,
                            memo: Some(memo.clone()),
                        }),
                        Effect::Fetch { id, url, .. } if url.path() == "/robots.txt" => Some(
                            response(*id, url, "text/plain", &format!("User-agent: *\n{policy}")),
                        ),
                        _ => None,
                    },
                )
            };
        let fresh = search(false);
        let replay = search(true);
        assert_eq!(replay.stats.fresh_memos, 1);
        assert_eq!(replay.trace[4], "place");
        assert_eq!(replay.trace[5..], fresh.trace[4..]);
        assert!(replay.places.last() == fresh.places.last());
    }
}

#[test]
fn an_open_waiting_for_landing_policy_times_out_at_the_deadline() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    let landing = Url::parse("https://docs.acme.com/price").unwrap();
    let deadline = asked().elapsed;
    let (mut session, effects) = open(held, "Pricing", asked());
    let (id, _) = open_fetch(&effects, "/pricing");
    let effects = session.handle(response(
        id,
        &landing,
        "text/html",
        "<h2 id='tiers'>Tiers</h2>",
    ));
    let (id, url) = open_fetch(&effects, "/robots.txt");
    assert_eq!(url.origin(), landing.origin());
    let effects = session.handle(Input::Elapsed { time: deadline });
    assert!(session
        .handle(response(id, &url, "text/plain", "User-agent: *\nAllow: /"))
        .is_empty());
    let (held, remembered, stats) = open_complete(session, effects);
    let pricing = section(held.place(), "Pricing");
    assert_eq!(
        pricing.read,
        Some(ReadState::Refused {
            failure: Failure::Timeout
        })
    );
    assert!(pricing.children.is_empty());
    assert!(!remembered);
    assert_eq!(
        stats.phases[&Phase::Section].refused.get(&Failure::Timeout),
        Some(&1)
    );
    assert!(!stats.phases[&Phase::Section]
        .refused
        .contains_key(&Failure::Robots));
}

#[test]
fn landing_policy_precedes_section_acceptance_and_is_shared_by_origin() {
    let landing = Url::parse("https://docs.acme.com/private").unwrap();
    for (policy, allowed) in [
        (Ok("User-agent: *\nAllow: /"), true),
        (Ok("User-agent: *\nDisallow: /private"), false),
        (Err(Failure::Unavailable), false),
    ] {
        let result = run(cfg(), "acme", RESULT, |effect| match effect {
            Effect::Fetch { id, url, .. } if matches!(url.path(), "/news" | "/pricing") => Some(
                response(*id, &landing, "text/html", "<h2 id='member'>Member</h2>"),
            ),
            Effect::Fetch { id, url, .. } if url.origin() == landing.origin() => {
                Some(match policy {
                    Ok(text) => response(*id, url, "text/plain", text),
                    Err(failure) => Input::Fetch {
                        id: *id,
                        result: Err(failure),
                    },
                })
            }
            _ => None,
        });
        assert_eq!(
            result
                .trace
                .iter()
                .filter(|e| *e == "fetch docs.acme.com/robots.txt")
                .count(),
            1
        );
        let reads = &result.stats.phases[&Phase::Section];
        assert_eq!(reads.completed, 2);
        assert_eq!(
            reads.refused.get(&Failure::Robots).copied().unwrap_or(0),
            if allowed { 0 } else { 2 }
        );
        if allowed {
            let place = result.held.as_ref().unwrap().place();
            assert!(place
                .sections
                .iter()
                .any(|e| e.read == Some(ReadState::Read)
                    && e.children.iter().any(|c| c.label == "Member")));
        } else {
            assert!(result.memo.is_none());
            assert!(result
                .places
                .iter()
                .flat_map(|p| &p.sections)
                .all(|e| e.children.is_empty()));
        }
    }
}

#[test]
fn an_open_charges_its_landing_policy_to_both_budgets() {
    let held = run(asked(), "acme", RESULT, |_| None).held.unwrap();
    let landing = Url::parse("https://docs.acme.com/price").unwrap();
    let body = "<h2 id='tiers'>Tiers</h2>";
    for config in [
        Config {
            fetches: 1,
            ..asked()
        },
        Config {
            total_bytes: body.len() as u64,
            ..asked()
        },
    ] {
        let (mut session, effects) = open(held.clone(), "Pricing", config);
        let (id, _) = open_fetch(&effects, "/pricing");
        let effects = session.handle(response(id, &landing, "text/html", body));
        let (after, remembered, stats) = open_complete(session, effects);
        assert_eq!(
            section(after.place(), "Pricing").read,
            Some(ReadState::Refused {
                failure: Failure::Robots
            })
        );
        assert!(!remembered && !stats.budgets.is_empty());
    }
    let rules = "User-agent: *\nAllow: /\n";
    for (room, truncated, accepted) in [(rules.len(), false, true), (rules.len(), true, false)] {
        let (mut session, effects) = open(
            held.clone(),
            "Pricing",
            Config {
                total_bytes: (body.len() + room) as u64,
                ..asked()
            },
        );
        let (id, _) = open_fetch(&effects, "/pricing");
        let effects = session.handle(response(id, &landing, "text/html", body));
        let (id, url) = open_fetch(&effects, "/robots.txt");
        assert!(
            matches!(&effects[0], Effect::Fetch { max_bytes, .. } if *max_bytes as usize == room)
        );
        let mut input = response(id, &url, "text/plain", rules);
        if let Input::Fetch {
            result: Ok(result), ..
        } = &mut input
        {
            result.truncated = truncated;
        }
        let effects = session.handle(input);
        let (after, remembered, stats) = open_complete(session, effects);
        assert_eq!(remembered, accepted);
        assert_eq!(
            section(after.place(), "Pricing").read == Some(ReadState::Read),
            accepted
        );
        assert_eq!(stats.budgets.contains(&Budget::TotalBytes), !accepted);
    }
    let (mut session, effects) = open(held, "Pricing", asked());
    let (id, _) = open_fetch(&effects, "/pricing");
    let effects = session.handle(response(id, &landing, "text/html", body));
    let (id, url) = open_fetch(&effects, "/robots.txt");
    assert_eq!(url.origin(), landing.origin());
    let rules = "User-agent: *\nDisallow: /price";
    let policy_landing = Url::parse("https://rules.acme.com/robots.txt").unwrap();
    let effects = session.handle(response(id, &policy_landing, "text/plain", rules));
    let (after, remembered, stats) = open_complete(session, effects);
    assert_eq!(stats.phases[&Phase::Robots].bytes, rules.len() as u64);
    assert_eq!(
        section(after.place(), "Pricing").read,
        Some(ReadState::Refused {
            failure: Failure::Robots
        })
    );
    assert!(!remembered);
}

#[test]
fn search_landing_policy_obeys_search_caps_and_coalesces_concurrent_redirects() {
    let landing = Url::parse("https://docs.acme.com/private").unwrap();
    let body = "<h2 id='private'>Restricted</h2>";
    for (config, budget) in [
        (
            Config {
                fetches: 3,
                ..cfg()
            },
            Some(Budget::Fetches),
        ),
        (
            Config {
                total_bytes: (NAV.len() + body.len()) as u64,
                ..cfg()
            },
            Some(Budget::TotalBytes),
        ),
        (
            Config {
                concurrent: 4,
                host_concurrent: 2,
                ..cfg()
            },
            None,
        ),
    ] {
        let run =
            run(config, "acme", RESULT, |effect| match effect {
                Effect::Fetch { id, url, .. } if matches!(url.path(), "/pricing" | "/news") => {
                    Some(response(*id, &landing, "text/html", body))
                }
                Effect::Fetch { id, url, .. } if url.origin() == landing.origin() => Some(
                    response(*id, url, "text/plain", "User-agent: *\nDisallow: /"),
                ),
                _ => None,
            });
        assert!(run.memo.is_none());
        let denials = run.stats.phases[&Phase::Section].refused[&Failure::Robots];
        if let Some(budget) = budget {
            assert!(run.stats.budgets.contains(&budget));
            assert_eq!(run.stats.phases[&Phase::Robots].started, 1);
            assert_eq!(denials, 1);
        } else {
            assert_eq!(run.stats.phases[&Phase::Robots].started, 2);
            assert_eq!(denials, 2);
        }
    }
}

#[test]
fn opening_a_fragment_enriches_the_same_memo_row() {
    let initial = run(asked(), "acme", RESULT, |effect| match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
            *id,
            url,
            "text/html",
            "<nav><a href='/docs#setup'>Setup</a><a href='/docs#reference'>Reference</a></nav>",
        )),
        _ => None,
    });
    let (mut session, effects) = open(initial.held.unwrap(), "Reference", asked());
    let (id, url) = open_fetch(&effects, "/docs");
    let effects = session.handle(response(id, &url, "text/html", "<h2 id='cli'>CLI</h2>"));
    let memo = effects
        .iter()
        .find_map(|e| match e {
            Effect::RememberSite { site, memo, .. } => Some(SiteMemo::decode(memo, site).unwrap()),
            _ => None,
        })
        .unwrap();
    assert!(section(&memo.payload.place, "Setup").children.is_empty());
    assert!(!section(&memo.payload.place, "Reference")
        .children
        .is_empty());
}

#[test]
fn asked_reads_the_result_child_under_a_menu_only_parent() {
    let result = RESULT.replace(
        "https://acme.com/'>Acme workshop",
        "https://acme.com/guide'>Acme Docs",
    );
    let run = run(asked(), "acme docs", &result, |effect| {
        match effect {
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(*id, url, "text/html",
            "<nav><div><button>Resources</button><a href='/guide'>Docs</a><a href='/news'>News</a></div></nav>")),
        Effect::Fetch { id, url, .. } if url.path() == "/guide" => Some(response(*id, url, "text/html", "<h2>Reference</h2>")),
        _ => None,
    }
    });
    assert_eq!(
        run.trace.iter().filter(|e| e.ends_with("/guide")).count(),
        1
    );
    let place = run.held.unwrap();
    let menu = section(place.place(), "Resources");
    assert!(menu.menu_only);
    assert_eq!(
        menu.children
            .iter()
            .find(|c| c.key.as_url().path() == "/guide")
            .unwrap()
            .read,
        Some(ReadState::Read)
    );
}
#[test]
fn fresh_place_streams_complete_replacements() {
    let r = run(cfg(), "acme news", RESULT, |_| None);
    assert_eq!(
        r.trace,
        [
            "kind",
            "load",
            "layer",
            "lookup acme.com",
            "fetch acme.com/robots.txt",
            "fetch acme.com/",
            "place",
            "fetch acme.com/news",
            "place",
            "fetch acme.com/pricing",
            "place",
            "fetch acme.com/llms.txt",
            "fetch acme.com/sitemap.xml",
            "complete",
            "remember acme.com",
            "done"
        ]
    );
    assert!(r.places[0].sections.iter().all(|e| e.children.is_empty()));
    assert_eq!(r.places.last().unwrap().sections[0].children.len(), 2);
    assert_eq!(r.stats.phases[&Phase::Section].started, 2);
    assert_eq!(r.stats.robots[&RobotsOutcome::Missing], 1);
    assert!(r.stats.budgets.is_empty());
}
#[test]
fn passage_first_citation_then_ranked_pages() {
    let r = run(
        Config {
            result_pages: 1,
            ..cfg()
        },
        "how to reset timer",
        include_str!("fixtures/engine-groups.html"),
        |e| {
            if let Effect::Fetch { id, url, .. } = e {
                if url.path() == "/guide" {
                    return Some(response(
                        *id,
                        url,
                        "text/html",
                        "<main><p>Reset the timer using the side button.</p></main>",
                    ));
                }
            }
            None
        },
    );
    assert_eq!(
        r.trace,
        [
            "kind",
            "load",
            "layer",
            "passages",
            "fetch sample.example/robots.txt",
            "fetch sample.example/guide",
            "done"
        ]
    );
    assert_eq!(r.passages[0], ["The reset switch clears the saved timer."]);
}
#[test]
fn compare_resolves_one_missing_side_and_handles_unavailable() {
    let comparator = "acme vs other";
    let r = run(cfg(), comparator, RESULT, |e| match e {
        Effect::ReadResultsAnonymously { id, .. } => Some(Input::Results {
            id: *id,
            result: Ok(doc(ENGINE, &RESULT.replace("acme.com", "other.com"))),
        }),
        Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
            *id,
            url,
            "text/html",
            "<nav><a href='/about'>About</a></nav>",
        )),
        _ => None,
    });
    assert_eq!(
        r.trace,
        [
            "kind",
            "load",
            "layer",
            "lookup acme.com",
            "fetch duckduckgo.com/robots.txt",
            "anon other",
            "lookup other.com",
            "fetch acme.com/robots.txt",
            "fetch acme.com/",
            "place",
            "fetch other.com/robots.txt",
            "fetch other.com/",
            "place",
            "fetch acme.com/llms.txt",
            "fetch other.com/llms.txt",
            "fetch acme.com/sitemap.xml",
            "fetch other.com/sitemap.xml",
            "complete",
            "remember acme.com",
            "complete",
            "remember other.com",
            "compare",
            "done"
        ]
    );
    let r = run(cfg(), comparator, RESULT, |_| None);
    assert!(!r.trace.iter().any(|e| e == "compare"));
    assert_eq!(
        r.stats.phases[&Phase::AnonymousResults].refused[&Failure::Unavailable],
        1
    );
}
#[test]
fn memo_replay_stale_and_invalid_versions() {
    let base = run(cfg(), "acme", RESULT, |_| None);
    let memo = base.memo.unwrap();
    let answer = |c, bytes: &Vec<u8>| {
        run(c, "acme", RESULT, |e| {
            if let Effect::LookupSite { id, .. } = e {
                Some(Input::Cache {
                    id: *id,
                    memo: Some(bytes.clone()),
                })
            } else {
                None
            }
        })
    };
    assert_eq!(
        answer(cfg(), &memo).trace,
        [
            "kind",
            "load",
            "layer",
            "lookup acme.com",
            "complete",
            "done"
        ]
    );
    let stale = answer(
        Config {
            now: cfg().now + MEMO_TTL,
            ..cfg()
        },
        &memo,
    );
    assert_eq!(
        &stale.trace[4..7],
        ["stale", "fetch acme.com/robots.txt", "fetch acme.com/"]
    );
    for invalid in [
        vec![b' '; MAX_MEMO_BYTES + 1],
        br#"{"version":0}"#.to_vec(),
        br#"{"version":2}"#.to_vec(),
        br#"{"version":7}"#.to_vec(),
        b"null".to_vec(),
    ] {
        assert_eq!(answer(cfg(), &invalid).trace, base.trace);
    }
}
#[test]
fn disallowed_paths_robots_failures_and_redirects() {
    for failure in [Failure::Server, Failure::Unreadable, Failure::Timeout] {
        let r = run(cfg(), "acme", RESULT, |e| match e {
            Effect::Fetch { id, url, .. } if url.path() == "/robots.txt" => Some(Input::Fetch {
                id: *id,
                result: Err(failure),
            }),
            _ => None,
        });
        assert_eq!(
            r.trace,
            [
                "kind",
                "load",
                "layer",
                "lookup acme.com",
                "fetch acme.com/robots.txt",
                "place_failed",
                "done"
            ]
        );
        assert_eq!(r.stats.phases[&Phase::Entry].refused[&Failure::Robots], 1);
    }
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.path() == "/robots.txt" => Some(response(
            *id,
            url,
            "text/plain",
            "User-agent: *\nDisallow: /pricing\nDisallow: /llms.txt\nDisallow: /sitemap.xml",
        )),
        _ => None,
    });
    for phase in [Phase::Section, Phase::Llms, Phase::Sitemap] {
        assert_eq!(r.stats.phases[&phase].refused[&Failure::Robots], 1);
    }
    assert!(r.places.last().unwrap().notes.robots_disallowed);
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
            *id,
            &Url::parse("https://www.acme.com/start").unwrap(),
            "text/html",
            NAV,
        )),
        _ => None,
    });
    assert_eq!(r.places[0].entry.as_str(), "https://www.acme.com/");
    assert!(
        r.trace
            .iter()
            .position(|s| s == "fetch www.acme.com/robots.txt")
            < r.trace
                .iter()
                .position(|s| s == "fetch www.acme.com/pricing")
    );
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
            *id,
            &Url::parse("https://unrelated.example/").unwrap(),
            "text/html",
            NAV,
        )),
        _ => None,
    });
    assert!(r.places.is_empty());
    assert_eq!(r.stats.phases[&Phase::Entry].refused[&Failure::External], 1);
}
#[test]
fn unavailable_render_settles_and_preserves_the_shell() {
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
            *id,
            url,
            "text/html",
            include_str!("fixtures/shell.html"),
        )),
        _ => None,
    });
    assert_eq!(
        r.trace,
        [
            "kind",
            "load",
            "layer",
            "lookup acme.com",
            "fetch acme.com/robots.txt",
            "fetch acme.com/",
            "place",
            "render",
            "fetch acme.com/llms.txt",
            "fetch acme.com/sitemap.xml",
            "complete",
            "done"
        ]
    );
    assert_eq!(
        r.stats.phases[&Phase::Render].refused[&Failure::Unavailable],
        1
    );
}
#[test]
fn every_budget_settles() {
    use Budget::*;
    let cases = [
        (
            Config {
                fetches: 1,
                ..cfg()
            },
            Fetches,
        ),
        (
            Config {
                host_fetches: 1,
                ..cfg()
            },
            HostFetches,
        ),
        (
            Config {
                concurrent: 0,
                ..cfg()
            },
            Concurrent,
        ),
        (
            Config {
                host_concurrent: 0,
                ..cfg()
            },
            HostConcurrent,
        ),
        (
            Config {
                html_bytes: 1,
                ..cfg()
            },
            HtmlBytes,
        ),
        (
            Config {
                xml_bytes: 0,
                ..cfg()
            },
            XmlBytes,
        ),
        (
            Config {
                text_bytes: 0,
                ..cfg()
            },
            TextBytes,
        ),
        (
            Config {
                section_pages: 1,
                ..cfg()
            },
            SectionPages,
        ),
        (
            Config {
                result_pages: 0,
                ..cfg()
            },
            ResultPages,
        ),
        (
            Config {
                elapsed: Duration::ZERO,
                ..cfg()
            },
            Elapsed,
        ),
        (
            Config {
                last_start: Duration::ZERO,
                ..cfg()
            },
            LastStart,
        ),
        (
            Config {
                timeout: Duration::ZERO,
                ..cfg()
            },
            Timeout,
        ),
    ];
    for (c, limit) in cases {
        let q = if limit == ResultPages {
            "how does acme work"
        } else {
            "acme"
        };
        assert!(
            run(c, q, RESULT, |_| None).stats.budgets.contains(&limit),
            "{limit:?}"
        );
    }
}
#[test]
fn cancel_and_duplicate_inputs_at_every_stage() {
    for cutoff in 0..9 {
        let (mut s, start) = Session::start(cfg(), "acme").unwrap();
        let mut events: VecDeque<_> = start.into();
        let mut delivered = 0;
        while let Some(effect) = events.pop_front() {
            let id = effect.id();
            let wrong = Input::Cache {
                id: Id {
                    session: id.session + 1,
                    ..id
                },
                memo: None,
            };
            assert!(s.handle(wrong).is_empty());
            let input = match effect {
                Effect::LoadResults { .. } => Input::Results {
                    id,
                    result: Ok(doc(ENGINE, RESULT)),
                },
                Effect::LookupSite { .. } => Input::Cache { id, memo: None },
                Effect::Fetch { url, .. } if url.path() == "/robots.txt" => {
                    response(id, &url, "text/plain", "")
                }
                Effect::Fetch { url, .. } if url.as_str() == HOME => {
                    response(id, &url, "text/html", NAV)
                }
                Effect::Fetch { .. } => Input::Fetch {
                    id,
                    result: Err(Failure::Missing),
                },
                _ => continue,
            };
            if delivered == cutoff {
                let stop = s.handle(Input::Cancel);
                assert!(matches!(
                    stop.last(),
                    Some(Effect::Emit {
                        event: MapEvent::End {
                            outcome: EndOutcome::Cancelled,
                            stats: Stats {
                                cancelled: true,
                                ..
                            }
                        },
                        ..
                    })
                ));
                assert!(stop[..stop.len() - 1].iter().all(|e| matches!(
                    e,
                    Effect::Emit {
                        event: MapEvent::Place { .. } | MapEvent::PlaceFailed { .. },
                        ..
                    }
                )));
                assert!(s.handle(input).is_empty());
                break;
            }
            delivered += 1;
            events.extend(s.handle(input));
            assert!(s
                .handle(Input::Fetch {
                    id,
                    result: Err(Failure::Server)
                })
                .is_empty());
            assert!(s
                .handle(Input::Results {
                    id,
                    result: Err(Failure::Server)
                })
                .is_empty());
        }
        assert!(s.handle(Input::Cancel).is_empty());
    }
}
proptest! {
    #[test]
    fn arbitrary_delivery_respects_policy_identity_and_caps(ops in proptest::collection::vec(any::<u8>(),1..70), max in 0usize..14, host_max in 0usize..9, slots in 1usize..5){
        let c=Config{fetches:max as u32,host_fetches:host_max as u32,concurrent:slots as u32,host_concurrent:slots as u32,..cfg()};
        let (mut s,start)=Session::start(c,"acme").unwrap();
        let mut emitted=start;let mut pending=Vec::new();
        let mut requests=0usize;let mut done=0;let mut robots_read=false;
        for op in ops.into_iter().chain([255,255]) {
            for e in emitted.drain(..){
                if let Effect::Fetch{ref url,..}=e{
                    requests+=1;
                    prop_assert!(requests<=max.min(host_max));
                    prop_assert!(url.path()=="/robots.txt" || robots_read);
                    prop_assert_ne!(url.path(),"/pricing");
                }
                match e{Effect::Emit{event:MapEvent::End{stats:_,..},..}=>done+=1,Effect::Emit{..}|Effect::RememberSite{..}=>{},_=>pending.push(e)}
            }
            prop_assert!(done<=1);
            prop_assert!(pending.iter().filter(|e|matches!(e,Effect::Fetch{..})).count()<=slots,"too many simultaneous fetches");
            let input=if op==255{Input::Cancel}else if op%17==0{Input::Elapsed{time:Duration::from_secs(u64::from(op%20))}}else if op%7==0 || pending.is_empty(){Input::Fetch{id:Id{session:42,sequence:1000+u32::from(op)},result:Err(Failure::Unreadable)}}else{
                let i=usize::from(op)%pending.len();let e=pending.swap_remove(i);let id=e.id();
                match e{
                    Effect::LoadResults{..}=>Input::Results{id,result:Ok(doc(ENGINE,RESULT))},
                    Effect::LookupSite{..}=>Input::Cache{id,memo:Some(vec![op;usize::from(op)])},
                    Effect::Fetch{url,..} if url.path()=="/robots.txt"=>{robots_read=true;response(id,&url,"text/plain","User-agent: *\nDisallow: /pricing")},
                    Effect::Fetch{url,..} if url.path()=="/"=>response(id,&url,"text/html",NAV),
                    _=>Input::Fetch{id,result:Err(Failure::Missing)},
                }
            };
            emitted=s.handle(input);
        }
        prop_assert!(emitted.is_empty());
        prop_assert_eq!(done,1);
    }
}

#[test]
fn malformed_memo_cannot_supply_an_unrelated_destination() {
    let original = run(cfg(), "acme", RESULT, |_| None).memo.unwrap();
    let site = PlaceKey::from_url(&Url::parse(HOME).unwrap()).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
    for raw in [
        "javascript:alert(1)",
        "https://other.example/unrelated",
        "https://user@acme.com/",
    ] {
        value["payload"]["place"]["sections"][0]["key"] = raw.into();
        assert!(SiteMemo::decode(&serde_json::to_vec(&value).unwrap(), &site).is_err());
    }
    assert!(matches!(
        SiteMemo::decode(&vec![0; MAX_MEMO_BYTES + 1], &site),
        Err(MemoError::Limit)
    ));
}
#[test]
fn media_headers_and_truncation_have_typed_outcomes() {
    for (length, accepted) in [
        (MAX_MEDIA_TYPE_BYTES, true),
        (MAX_MEDIA_TYPE_BYTES + 1, false),
    ] {
        let media = format!("text/html;{}", "x".repeat(length - 10));
        let r = run(cfg(), "acme", RESULT, |e| match e {
            Effect::Fetch { id, url, .. } if url.as_str() == HOME => {
                Some(response(*id, url, &media, NAV))
            }
            _ => None,
        });
        assert_eq!(!r.places.is_empty(), accepted);
        if !accepted {
            assert_eq!(
                r.stats.phases[&Phase::Entry].refused[&Failure::ContentType],
                1
            );
        }
    }
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.path() == "/llms.txt" => Some(Input::Fetch {
            id: *id,
            result: Ok(FetchResult {
                final_url: url.clone(),
                content_type: "text/plain".into(),
                charset: None,
                bytes: vec![],
                truncated: true,
            }),
        }),
        _ => None,
    });
    assert!(r.stats.places[&0].llms_truncated);
    assert!(r.stats.budgets.contains(&Budget::TextBytes));
}
#[test]
fn late_time_limits_allow_only_completions_and_one_terminal_event() {
    let (mut session, start) = Session::start(cfg(), "acme vs other").unwrap();
    let id = start[1].id();
    assert!(session
        .handle(Input::Elapsed { time: LAST_START })
        .is_empty());
    let end = session.handle(Input::Results {
        id,
        result: Ok(doc(ENGINE, RESULT)),
    });
    assert_eq!(
        end.iter().map(name).collect::<Vec<_>>(),
        ["layer", "place_failed", "place_failed", "done"]
    );
    assert!(
        matches!(end.last(),Some(Effect::Emit{event:MapEvent::End{stats:s,..},..}) if s.budgets.contains(&Budget::LastStart))
    );
    let (mut session, start) = Session::start(cfg(), "acme").unwrap();
    let id = start[1].id();
    assert!(matches!(
        session
            .handle(Input::Elapsed { time: MAX_ELAPSED })
            .as_slice(),
        [Effect::Emit {
            event: MapEvent::End { stats: _, .. },
            ..
        }]
    ));
    assert!(session
        .handle(Input::Results {
            id,
            result: Ok(doc(ENGINE, RESULT))
        })
        .is_empty());
}
#[test]
fn cross_domain_section_redirect_only_changes_the_landing() {
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.path() == "/pricing" => Some(response(
            *id,
            &Url::parse("https://other.example/new").unwrap(),
            "text/html",
            "<nav><a href='/injected'>Injected</a></nav>",
        )),
        _ => None,
    });
    let p = &r.places.last().unwrap().sections[0];
    assert!(p.off_site && p.children.is_empty());
    assert_eq!(p.key.as_str(), "https://other.example/new");
    assert!(!r.trace.iter().any(|e| e.contains("other.example")));
}

#[test]
fn a_section_landing_in_another_tenant_contributes_nothing() {
    let results = "<main><article><h2><a href='https://github.com/org/first'>GitHub first</a></h2></article></main>";
    let r = run(cfg(), "github", results, |e| {
        match e {
        Effect::Fetch { id, url, .. } if url.path() == "/org/first" => Some(response(
            *id,
            url,
            "text/html",
            "<title>first</title><nav><a href='/org/first/pricing'>Pricing</a><a href='/org/first/news'>News</a></nav>",
        )),
        Effect::Fetch { id, url, .. } if url.path() == "/org/first/pricing" => Some(response(
            *id,
            &Url::parse("https://github.com/org/second/pricing").unwrap(),
            "text/html",
            include_str!("fixtures/section-pricing.html"),
        )),
        Effect::Fetch { id, url, .. } if url.path() == "/org/first/news" => Some(response(
            *id,
            url,
            "text/html",
            include_str!("fixtures/section-changes.html"),
        )),
        _ => None,
    }
    });
    let place = r.places.last().unwrap();
    assert_eq!(place.key.tenant.as_deref(), Some("/org/first"));
    let entry = |label: &str| place.sections.iter().find(|e| e.label == label).unwrap();
    let moved = entry("Pricing");
    assert_eq!(moved.key.as_str(), "https://github.com/org/second/pricing");
    assert!(moved.children.is_empty() && !moved.off_site);
    assert!(moved.locator == Locator::default());
    assert_eq!(
        moved.read,
        Some(ReadState::Refused {
            failure: Failure::External
        })
    );
    assert!(!entry("News").children.is_empty());
    assert_eq!(
        r.stats.phases[&Phase::Section].refused[&Failure::External],
        1
    );
}

#[test]
fn named_place_passage_shares_one_entry_read() {
    let r = run(cfg(), "how do acme.com timers work", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
            *id,
            url,
            "text/html",
            "<main><p>Acme.com timers work with a daily reset.</p></main>",
        )),
        _ => None,
    });
    assert_eq!(
        r.trace,
        [
            "kind",
            "load",
            "layer",
            "lookup acme.com",
            "fetch acme.com/robots.txt",
            "fetch acme.com/",
            "place",
            "fetch acme.com/llms.txt",
            "fetch acme.com/sitemap.xml",
            "passages",
            "complete",
            "remember acme.com",
            "done"
        ]
    );
    assert_eq!(r.passages[0], ["Acme.com timers work with a daily reset."]);
}
#[test]
fn stale_identical_place_still_emits_fresh_replacement() {
    let html = "<title>Acme</title><nav><a href='/about'>About</a></nav>";
    let first = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => {
            Some(response(*id, url, "text/html", html))
        }
        _ => None,
    });
    let second = run(
        Config {
            now: cfg().now + MEMO_TTL,
            ..cfg()
        },
        "acme",
        RESULT,
        |e| match e {
            Effect::LookupSite { id, .. } => Some(Input::Cache {
                id: *id,
                memo: first.memo.clone(),
            }),
            Effect::Fetch { id, url, .. } if url.as_str() == HOME => {
                Some(response(*id, url, "text/html", html))
            }
            _ => None,
        },
    );
    assert_eq!(second.places.len(), 3);
    assert!(second.places[0] == second.places[1]);
    assert_eq!(second.stats.stale_memos, 1);
    assert!(
        second.trace.iter().position(|e| e == "stale")
            < second.trace.iter().position(|e| e == "place")
    );
}

#[test]
fn results_failures_and_wall_events_are_terminal() {
    for result in [
        Err(Failure::Unavailable),
        Ok(doc(ENGINE, "<h1>Verify you are human</h1>")),
    ] {
        let (mut s, start) = Session::start(cfg(), "acme").unwrap();
        let id = start[1].id();
        assert!(matches!(
            s.handle(Input::Results { id, result }).as_slice(),
            [Effect::Emit {
                event: MapEvent::End {
                    outcome: EndOutcome::Failed {
                        failure: Failure::Unavailable | Failure::Challenge
                    },
                    ..
                },
                ..
            }]
        ));
        assert!(s.handle(Input::Cancel).is_empty());
    }
}
#[test]
fn passage_updates_include_answers_from_other_cited_pages() {
    let r = run(
        Config {
            result_pages: 2,
            ..cfg()
        },
        "how to reset timer",
        include_str!("fixtures/engine-groups.html"),
        |e| match e {
            Effect::Fetch { id, url, .. } if url.path() == "/item" => Some(response(
                *id,
                url,
                "text/html",
                "<main><p>Reset the timer using the side button.</p></main>",
            )),
            _ => None,
        },
    );
    assert_eq!(r.passages.len(), 2);
    assert_eq!(
        r.passages[1],
        [
            "The reset switch clears the saved timer.",
            "Reset the timer using the side button."
        ]
    );
}

#[test]
fn repository_memo_cannot_cross_tenants_or_store_result_evidence() {
    let search = |repo: &str, memo: Option<Vec<u8>>| {
        let root = format!("/org/{repo}");
        let html = include_str!("fixtures/heading-sitelinks.html")
            .replace("https://acme.com/", &format!("https://github.com{root}/"))
            .replace("Acme tools", "GitHub repository")
            .replace(
                &format!("{root}/\""),
                &format!("{root}/tree/main?person=private\""),
            )
            .replace("/products", "/private-plans");
        run(cfg(), "github", &html, |e| match e {
            Effect::LookupSite { id, site } => {
                assert_eq!(site.tenant.as_deref(), Some(root.as_str()));
                Some(Input::Cache {
                    id: *id,
                    memo: memo.clone(),
                })
            }
            Effect::Fetch { id, url, .. } if url.path() == root => {
                assert!(url.query().is_none());
                Some(response(
                    *id,
                    url,
                    "text/html",
                    &format!("<title>{repo}</title><nav><a href='{root}/about'>About</a></nav>"),
                ))
            }
            _ => None,
        })
    };
    let first = search("first", None);
    assert!(first.places.last().unwrap().sections.iter().any(|e| e
        .key
        .as_url()
        .path()
        .ends_with("private-plans")));
    let memo = first.memo.unwrap();
    let stored = std::str::from_utf8(&memo).unwrap();
    for private in ["tree/main", "person=", "private-plans", "EngineSitelink"] {
        assert!(!stored.contains(private));
    }
    let json: serde_json::Value = serde_json::from_slice(&memo).unwrap();
    assert_eq!(
        json["payload"]["place"]["entry"],
        "https://github.com/org/first"
    );
    assert!(json["payload"].get("read_at").is_none());
    let next = search("second", Some(memo));
    assert_eq!(next.stats.rejected_memos, 1);
    assert_eq!(next.stats.fresh_memos, 0);
    assert!(next.places.iter().all(|p| p.title == "second"));
}

#[test]
fn a_redirected_robots_file_governs_the_landed_origin_only_as_its_own_file() {
    for (landing, allowed, reads) in [
        ("https://www.acme.com/robots.txt", true, 1),
        ("https://www.acme.com/en/robots.txt", true, 2),
        ("https://www.acme.com/robots.txt?lang=en", true, 2),
        ("https://other.com/robots.txt", false, 1),
        ("https://acme.com/consent", false, 1),
    ] {
        let r = run(cfg(), "acme", RESULT, |e| match e {
            Effect::Fetch { id, url, .. } if url.path() == "/robots.txt" => Some(response(
                *id,
                &Url::parse(landing).unwrap(),
                "text/plain",
                "User-agent: *\nDisallow: /pricing",
            )),
            Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
                *id,
                &Url::parse("https://www.acme.com/").unwrap(),
                "text/html",
                NAV,
            )),
            _ => None,
        });
        assert_eq!(r.stats.phases[&Phase::Robots].started, reads, "{landing}");
        assert_eq!(
            r.trace
                .iter()
                .filter(|s| s.as_str() == "fetch www.acme.com/robots.txt")
                .count() as u32,
            reads - 1
        );
        assert_eq!(!r.places.is_empty(), allowed);
        assert!(!r.trace.iter().any(|s| s.ends_with("/pricing")));
        if allowed {
            assert_eq!(r.stats.phases[&Phase::Section].refused[&Failure::Robots], 1);
        } else {
            assert_eq!(
                r.stats.phases[&Phase::Robots].refused[&Failure::External],
                1
            );
        }
    }
}

#[test]
fn sitemap_samples_obey_read_byte_and_section_bounds() {
    let robots = (0..10)
        .map(|n| format!("Sitemap: https://acme.com/map-{n}.xml"))
        .collect::<Vec<_>>()
        .join("\n");
    for n in [SITEMAP_SECTION_THRESHOLD - 1, SITEMAP_SECTION_THRESHOLD] {
        let nav = (0..n - 1)
            .map(|i| format!("<a href='/s{i}'>S{i}</a>"))
            .collect::<String>();
        let mut maps = Vec::new();
        let r = run(cfg(), "acme", RESULT, |e| match e {
            Effect::Fetch { id, url, .. } if url.path() == "/robots.txt" => {
                Some(response(*id, url, "text/plain", &robots))
            }
            Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
                *id,
                url,
                "text/html",
                &format!("<nav>{nav}</nav>"),
            )),
            Effect::Fetch { id, url, .. } if url.path() == "/llms.txt" => {
                Some(response(*id, url, "text/plain", "## More\n- [Item](/more)"))
            }
            Effect::Fetch {
                id,
                url,
                expect: Expect::Xml,
                max_bytes,
                ..
            } => {
                assert_eq!(*max_bytes, 512 * 1024);
                maps.push(url.path().to_owned());
                if maps.len() == 1 {
                    let records = ["posts", "fr-pages", "en-docs"]
                        .map(|name| {
                            format!("<sitemap><loc>https://acme.com/{name}.xml</loc></sitemap>")
                        })
                        .join("");
                    Some(response(
                        *id,
                        url,
                        "application/xml",
                        &format!("<sitemapindex>{records}</sitemapindex>"),
                    ))
                } else {
                    let mut bytes =
                        b"<urlset><url><loc>https://acme.com/sampled</loc></url>".to_vec();
                    bytes.resize(*max_bytes as usize - 1, b' ');
                    bytes.push(b'<');
                    Some(Input::Fetch {
                        id: *id,
                        result: Ok(FetchResult {
                            final_url: url.clone(),
                            content_type: "application/xml".into(),
                            charset: None,
                            bytes,
                            truncated: true,
                        }),
                    })
                }
            }
            _ => None,
        });
        if n == SITEMAP_SECTION_THRESHOLD {
            assert!(maps.is_empty());
        } else {
            assert_eq!(maps, ["/map-0.xml", "/en-docs.xml"]);
            assert_eq!(
                r.stats.phases[&Phase::Sitemap].started,
                MAX_SITEMAP_READS as u32
            );
            assert!(r.stats.places[&0].sitemap_truncated);
            assert!(r
                .places
                .last()
                .unwrap()
                .sections
                .iter()
                .any(|e| e.label == "Sampled"));
        }
    }
}

#[test]
fn section_ids_and_reads_survive_landing_refusal_and_budget() {
    let r = run(
        Config {
            section_pages: 2,
            ..cfg()
        },
        "acme",
        RESULT,
        |e| {
            match e{
        Effect::Fetch{id,url,..} if url.path()=="/"=>Some(response(*id,url,"text/html","<nav><a href='/docs'>Docs</a><a href='/news'>News</a><a href='/pricing'>Prices</a></nav>")),
        Effect::Fetch{id,url,..} if url.path()=="/docs"=>Some(response(*id,&url.join("/guide").unwrap(),"text/html","<h2 id='guide'>Guide</h2>")),
        Effect::Fetch{id,url,..} if url.path()=="/news"=>Some(Input::Fetch{id:*id,result:Err(Failure::Server)}),
        _=>None
    }
        },
    );
    let first = &r.places[0];
    let last = r.places.last().unwrap();
    assert!(first
        .sections
        .iter()
        .all(|e| e.read == Some(ReadState::Queued)));
    assert_eq!(
        first.sections.iter().map(|e| &e.id).collect::<Vec<_>>(),
        last.sections.iter().map(|e| &e.id).collect::<Vec<_>>()
    );
    assert_eq!(last.sections[0].key.as_url().path(), "/guide");
    assert_eq!(last.sections[0].read, Some(ReadState::Read));
    assert_eq!(
        last.sections[1].read,
        Some(ReadState::Refused {
            failure: Failure::Server
        })
    );
    assert_eq!(
        last.sections[2].read,
        Some(ReadState::Skipped {
            budget: Budget::SectionPages
        })
    );
}

#[test]
fn deep_seed_and_root_are_separate_reads_when_the_plan_names_the_section_or_passage() {
    let results = RESULT
        .replace("acme.com/", "acme.com/pricing?plan=one")
        .replace("Acme workshop", "Acme pricing");
    for query in ["acme pricing", "how do acme.com timers work"] {
        let r = run(cfg(), query, &results, |e| {
            match e{
            Effect::Fetch{id,url,..} if url.path()=="/"=>Some(response(*id,url,"text/html","<title>Workshop</title>")),
            Effect::Fetch{id,url,..} if url.path()=="/pricing"=>Some(response(*id,url,"text/html","<main><h2 id='plans'>Plans</h2><p>Acme.com timers work with a daily reset.</p></main>")),
            _=>None
        }
        });
        assert!(r.trace.iter().any(|s| s == "fetch acme.com/"));
        assert!(r.trace.iter().any(|s| s == "fetch acme.com/pricing"));
        assert_eq!(r.places.last().unwrap().entry.as_url().as_str(), HOME);
        assert!(!std::str::from_utf8(r.memo.as_ref().unwrap())
            .unwrap()
            .contains("plan=one"));
    }
}

#[test]
fn duplicate_ids_and_session_evidence_are_invalid_in_a_memo() {
    let memo = run(cfg(), "acme", RESULT, |_| None).memo.unwrap();
    let key = PlaceKey::from_url(&Url::parse(HOME).unwrap()).unwrap();
    let original: serde_json::Value = serde_json::from_slice(&memo).unwrap();
    for kind in ["id", "short_id", "long_id", "source", "read"] {
        let mut value = original.clone();
        let entries = &mut value["payload"]["place"]["sections"];
        match kind {
            "id" => entries[0]["children"][0]["id"] = entries[1]["id"].clone(),
            "short_id" => entries[0]["id"] = "f".repeat(site::ENTRY_ID_BYTES - 1).into(),
            "long_id" => entries[0]["id"] = "f".repeat(site::ENTRY_ID_BYTES + 1).into(),
            "source" => entries[0]["sources"] = serde_json::json!(["EngineSitelink"]),
            _ => entries[0]["read"] = "Queued".into(),
        }
        assert!(matches!(
            SiteMemo::decode(&serde_json::to_vec(&value).unwrap(), &key),
            Err(MemoError::Invalid)
        ));
    }
}

#[test]
fn stats_keep_engine_repeat_and_engine_owned_drop_counts() {
    let markup = include_str!(
        "../../zephium-agentic/src/provider_transport/decision/fixtures/search/google.html"
    );
    let r = run(
        Config {
            engine: zephium_core::search::SearchEngine::Google,
            ..cfg()
        },
        "rust async runtime",
        markup,
        |e| match e {
            Effect::LoadResults { id, .. } => Some(Input::Results {
                id: *id,
                result: Ok(doc("https://google.com/search", markup)),
            }),
            _ => None,
        },
    );
    assert_eq!((r.stats.results.own, r.stats.results.repeat), (1, 1));
}

#[test]
fn redirected_host_can_supply_a_live_place_without_writing_the_seeds_memo() {
    let r = run(cfg(), "acme", RESULT, |e| match e {
        Effect::Fetch { id, url, .. } if url.as_str() == HOME => Some(response(
            *id,
            &Url::parse("https://docs.acme.com/intro").unwrap(),
            "text/html",
            "<title>Manual</title>",
        )),
        _ => None,
    });
    assert_eq!(r.places.last().unwrap().key.host, "docs.acme.com");
    assert!(r.memo.is_none());
}

#[test]
fn robots_uses_its_own_ceiling_and_enforces_complete_rules_from_a_prefix() {
    let run = run(cfg(), "acme", RESULT, |effect| {
        let Effect::Fetch {
            id, url, max_bytes, ..
        } = effect
        else {
            return None;
        };
        match url.path() {
            "/robots.txt" => {
                assert_eq!(*max_bytes as usize, zephium_map::robots::MAX_ROBOTS_BYTES);
                let mut bytes = b"User-agent: *\nDisallow: /pricing\n#".to_vec();
                bytes.resize(*max_bytes as usize - b"\nDisallow: /".len(), b' ');
                bytes.extend_from_slice(b"\nDisallow: /");
                Some(Input::Fetch {
                    id: *id,
                    result: Ok(FetchResult {
                        final_url: url.clone(),
                        content_type: "text/plain".into(),
                        charset: None,
                        bytes,
                        truncated: true,
                    }),
                })
            }
            "/llms.txt" => {
                assert_eq!(*max_bytes as usize, MAX_TEXT_BYTES);
                None
            }
            "/pricing" => panic!("complete disallow line was ignored"),
            _ => None,
        }
    });
    assert!(run.stats.places[&0].robots_truncated);
    assert!(run.places.last().unwrap().notes.robots_disallowed);
}

#[test]
fn a_robots_sample_cut_before_any_rule_denies_the_site() {
    let r = run(
        Config {
            text_bytes: 1,
            ..cfg()
        },
        "acme",
        RESULT,
        |effect| match effect {
            Effect::Fetch {
                id, url, max_bytes, ..
            } if url.path() == "/robots.txt" => {
                assert_eq!(*max_bytes, 1);
                Some(response(
                    *id,
                    url,
                    "text/plain",
                    "User-agent: *\nAllow: /\n",
                ))
            }
            Effect::Fetch { .. } => panic!("read without robots evidence"),
            _ => None,
        },
    );
    assert_eq!(r.stats.robots[&RobotsOutcome::Unreadable], 1);
    assert_eq!(r.stats.phases[&Phase::Entry].refused[&Failure::Robots], 1);
    assert!(r.places.is_empty());
}

#[test]
fn cached_place_recomputes_focus_for_the_current_query() {
    let first = run(cfg(), "acme pricing", RESULT, |_| None);
    let memo = first.memo.unwrap();
    let first = first.places.last().unwrap();
    assert!(first
        .sections
        .iter()
        .any(|e| e.key.as_url().path() == "/pricing" && Some(&e.id) == first.focus.as_ref()));
    let next = run(cfg(), "acme news", RESULT, |e| match e {
        Effect::LookupSite { id, .. } => Some(Input::Cache {
            id: *id,
            memo: Some(memo.clone()),
        }),
        _ => None,
    });
    assert_eq!(next.stats.fresh_memos, 1);
    let place = next.places.last().unwrap();
    assert!(place
        .sections
        .iter()
        .any(|e| e.key.as_url().path() == "/news" && Some(&e.id) == place.focus.as_ref()));
}

#[test]
fn qualified_section_focus_requires_the_named_subject_and_fresh_focus_uses_editorial_sections() {
    let home = "<nav><a href='/docs'>Docs</a><a href='/guides/storage/docs'>Storage docs</a><a href='/blog'>Blog</a></nav>";
    for (q, expected) in [
        ("acme storage docs", Some("/guides/storage/docs")),
        ("acme rendering docs", None),
        ("acme news", Some("/blog")),
    ] {
        let run = run(cfg(), q, RESULT, |effect| match effect {
            Effect::Fetch { id, url, .. } if url.path() == "/" => {
                Some(response(*id, url, "text/html", home))
            }
            _ => None,
        });
        let place = run.places.last().unwrap();
        let entry = place
            .sections
            .iter()
            .find(|e| Some(&e.id) == place.focus.as_ref());
        assert_eq!(entry.map(|e| e.key.as_url().path()), expected, "{q}");
    }
}

#[test]
fn total_bytes_stops_new_reads_at_the_boundary_and_preserves_focus_order() {
    let query = "acme news";
    let small = run(cfg(), query, RESULT, |_| None);
    assert!(!small.stats.budgets.contains(&Budget::TotalBytes));
    let section_bytes = include_str!("fixtures/section-changes.html").len();
    let boundary = (NAV.len() + section_bytes) as u64;
    let capped = run(
        Config {
            total_bytes: boundary,
            ..cfg()
        },
        query,
        RESULT,
        |_| None,
    );
    assert_eq!(capped.stats.phases[&Phase::Section].started, 1);
    assert!(capped.trace.contains(&"fetch acme.com/news".into()));
    assert!(!capped.trace.contains(&"fetch acme.com/pricing".into()));
    assert!(capped.places.last().unwrap().sections.iter().any(|e| e.read
        == Some(ReadState::Skipped {
            budget: Budget::TotalBytes
        })));
    assert!(capped.stats.budgets.contains(&Budget::TotalBytes));
    let above = run(
        Config {
            total_bytes: boundary + 1,
            ..cfg()
        },
        query,
        RESULT,
        |_| None,
    );
    assert_eq!(above.stats.phases[&Phase::Section].started, 2);
    assert_eq!(
        above.stats.phases.values().map(|p| p.bytes).sum::<u64>(),
        boundary + 1
    );
    let zero = run(
        Config {
            total_bytes: 0,
            ..cfg()
        },
        query,
        RESULT,
        |_| None,
    );
    assert!(zero
        .stats
        .phases
        .iter()
        .all(|(phase, counts)| *phase == Phase::Results || counts.started == 0));
}

#[test]
fn in_flight_reads_reserve_the_remaining_byte_budget() {
    let result = run(
        Config {
            total_bytes: NAV.len() as u64 + 1,
            concurrent: 2,
            host_concurrent: 2,
            ..cfg()
        },
        "acme news",
        RESULT,
        |_| None,
    );
    assert_eq!(result.stats.phases[&Phase::Section].completed, 1);
    assert_eq!(result.stats.phases[&Phase::Llms].started, 0);
    assert!(result.stats.budgets.contains(&Budget::TotalBytes));
}

#[test]
fn explicit_focus_precedes_earlier_role_sections_even_for_a_nonfresh_search() {
    let result = run(
        Config {
            section_pages: 1,
            ..cfg()
        },
        "acme pricing",
        RESULT,
        |effect| {
            if let Effect::Fetch { id, url, .. } = effect {
                if url.path() == "/" {
                    return Some(response(*id,url,"text/html", "<title>Acme</title><nav><a href='/docs'>Documentation</a><a href='/pricing'>Pricing</a></nav>"));
                }
            }
            None
        },
    );
    assert!(result.trace.contains(&"fetch acme.com/pricing".into()));
    assert!(!result.trace.contains(&"fetch acme.com/docs".into()));
}

#[test]
fn a_passage_read_observes_the_decoded_size_of_robots() {
    let result = run(
        Config {
            total_bytes: 1,
            ..cfg()
        },
        "how to reset timer",
        include_str!("fixtures/engine-groups.html"),
        |effect| {
            if let Effect::Fetch { id, url, .. } = effect {
                if url.path() == "/robots.txt" {
                    return Some(response(*id, url, "text/plain", "\n"));
                }
            }
            None
        },
    );
    assert_eq!(result.stats.phases[&Phase::Passage].started, 0);
    assert!(result.stats.budgets.contains(&Budget::TotalBytes));
}

#[test]
fn unusable_bodies_still_spend_the_byte_budget() {
    let config = Config {
        total_bytes: 6 * 1024 * 1024,
        ..cfg()
    };
    let mut remaining = config.total_bytes as usize - NAV.len();
    let result = run(config, "acme news", RESULT, |effect| {
        if let Effect::Fetch { id, url, .. } = effect {
            if matches!(url.path(), "/news" | "/pricing") {
                let bytes = remaining.min(MAX_HTML_BYTES);
                remaining -= bytes;
                return Some(response(
                    *id,
                    url,
                    "application/octet-stream",
                    &" ".repeat(bytes),
                ));
            }
        }
        None
    });
    assert_eq!(remaining, 0);
    assert_eq!(result.stats.phases[&Phase::Section].completed, 2);
    assert_eq!(result.stats.phases[&Phase::Llms].started, 0);
    assert!(result.stats.budgets.contains(&Budget::TotalBytes));
}

#[test]
fn elapsed_before_initial_results_ends_in_a_typed_timeout() {
    let (mut session, _) = Session::start(cfg(), "acme").unwrap();
    let effects = session.handle(Input::Elapsed { time: MAX_ELAPSED });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Emit { event: MapEvent::End { outcome: EndOutcome::Failed { failure: Failure::Timeout }, stats }, .. }]
            if stats.phases[&Phase::Results].refused[&Failure::Timeout] == 1
    ));
}

#[test]
fn missing_comparison_side_reports_result_refusals_and_absent_seeds() {
    for (reply, expected) in [
        (Err(Failure::Unavailable), Failure::Unavailable),
        (Ok(doc(ENGINE, "<p>No results found</p>")), Failure::Missing),
    ] {
        let (mut session, start) = Session::start(cfg(), "acme vs other").unwrap();
        let mut effects: VecDeque<_> = session
            .handle(Input::Results {
                id: start[1].id(),
                result: Ok(doc(ENGINE, RESULT)),
            })
            .into();
        let id = loop {
            match effects.pop_front().unwrap() {
                Effect::ReadResultsAnonymously { id, .. } => break id,
                Effect::LookupSite { id, .. } => {
                    effects.extend(session.handle(Input::Cache { id, memo: None }))
                }
                Effect::Fetch { id, url, .. } => effects.extend(session.handle(response(
                    id,
                    &url,
                    "text/plain",
                    "User-agent: *\n",
                ))),
                _ => {}
            }
        };
        assert!(session.handle(Input::Results { id, result: reply }).iter().any(|effect| matches!(
            effect, Effect::Emit { event: MapEvent::PlaceFailed { slot: 1, failure }, .. } if *failure == expected
        )));
    }
}

#[test]
fn shell_and_wall_memos_cannot_short_circuit_entry_reads() {
    let base = run(cfg(), "acme", RESULT, |_| None);
    let memo = base.memo.unwrap();
    for field in ["shell", "wall"] {
        let mut data: serde_json::Value = serde_json::from_slice(&memo).unwrap();
        data["payload"]["place"]["notes"][field] = serde_json::Value::Bool(true);
        let raw = serde_json::to_vec(&data).unwrap();
        let next = run(cfg(), "acme", RESULT, |e| match e {
            Effect::LookupSite { id, .. } => Some(Input::Cache {
                id: *id,
                memo: Some(raw.clone()),
            }),
            _ => None,
        });
        assert_eq!(next.stats.rejected_memos, 1);
        assert!(next.trace.iter().any(|item| item == "fetch acme.com/"));
    }
}

#[test]
fn sitemap_fetch_requires_a_valid_media_type_essence() {
    for media in [
        "not-a-media-type+xml",
        "/rdf+xml",
        "application/xml/rdf+xml",
    ] {
        let r = run(cfg(), "acme", RESULT, |e| match e {
            Effect::Fetch { id, url, .. } if url.path() == "/sitemap.xml" => {
                Some(response(*id, url, media, "<urlset/>"))
            }
            _ => None,
        });
        assert_eq!(
            r.stats.phases[&Phase::Sitemap]
                .refused
                .get(&Failure::ContentType),
            Some(&1),
            "{media}"
        );
    }
}

#[test]
fn asked_probes_one_affine_section_and_focuses_only_observed_content() {
    for has_match in [true, false] {
        let run = run(asked(), "acme changelog", RESULT, |effect| match effect {
            Effect::Fetch { id, url, .. } if url.path() == "/" => Some(response(
                *id,
                url,
                "text/html",
                "<nav><a href='/news'>News</a><a href='/releases'>Releases</a></nav>",
            )),
            Effect::Fetch { id, url, .. } if url.path() == "/releases" => Some(response(
                *id,
                url,
                "text/html",
                if has_match {
                    "<aside><a href='/changes'>Changelog</a></aside>"
                } else {
                    "<aside><a href='/archive'>Archive</a></aside>"
                },
            )),
            _ => None,
        });
        assert_eq!(run.stats.phases[&Phase::Section].started, 1);
        assert!(run.stats.places[&0].probed_section);
        assert!(!run.trace.iter().any(|s| s.ends_with("/news")));
        let p = run.places.last().unwrap();
        assert_eq!(p.focus.is_some(), has_match);
        if has_match {
            let found = section(p, "Releases")
                .children
                .iter()
                .find(|e| e.label == "Changelog")
                .unwrap();
            assert_eq!(p.focus.as_ref(), Some(&found.id));
        }
    }
}

#[test]
fn top_up_uses_only_the_configured_engine_and_settles_even_on_failure() {
    use zephium_core::search::SearchEngine::*;
    for (engine, offset) in [
        (Google, Some(("start", "10"))),
        (Bing, Some(("first", "11"))),
        (Brave, Some(("offset", "1"))),
        (DuckDuckGo, Some(("s", "30"))),
        (Custom, None),
    ] {
        let cfg = Config {
            engine,
            custom_template: "https://search.example.org/?q={searchTerms}".into(),
            ..Default::default()
        };
        let (mut s, start) = Session::start(cfg, "best walking routes").unwrap();
        let Effect::LoadResults { id, url } = &start[1] else {
            panic!()
        };
        let html=format!("{RESULT}<form action='https://foreign.com/steal'><input type='hidden' name='s' value='30'></form>");
        let effects = s.handle(Input::Results {
            id: *id,
            result: Ok(doc(url.as_str(), &html)),
        });
        let next = effects.iter().find_map(|e| match e {
            Effect::LoadResults { id, url } => Some((*id, url)),
            _ => None,
        });
        assert!(effects.iter().any(|e|matches!(e,Effect::Emit{event:MapEvent::Destinations{list,more},..} if !list.is_empty() && *more==offset.is_some())));
        if let Some((k, v)) = offset {
            let (id, next) = next.unwrap();
            if engine == DuckDuckGo {
                assert_eq!(next.host_str(), Some("html.duckduckgo.com"));
                assert_eq!(next.path(), "/html/");
            } else {
                assert_eq!(next.origin(), url.origin());
            }
            assert!(next
                .query_pairs()
                .any(|(key, value)| key == k && value == v));
            for ok in [false, true] {
                let effects = s.handle(Input::Results {
                    id,
                    result: if ok {
                        Ok(doc(url.as_str(), RESULT))
                    } else {
                        Err(Failure::Timeout)
                    },
                });
                if ok {
                    assert!(effects.is_empty());
                } else {
                    assert!(effects.iter().any(|e| matches!(
                        e,
                        Effect::Emit {
                            event: MapEvent::Destinations { more: false, .. },
                            ..
                        }
                    )));
                }
                assert!(!effects
                    .iter()
                    .any(|e| matches!(e, Effect::LoadResults { .. })));
            }
        } else {
            assert!(next.is_none());
        }
    }
}

#[test]
fn a_duckduckgo_page_without_its_next_form_still_reads_on_past_the_results_it_showed() {
    let cfg = Config {
        engine: zephium_core::search::SearchEngine::DuckDuckGo,
        ..Config::default()
    };
    let (mut s, start) = Session::start(cfg, "nvidia").unwrap();
    let Effect::LoadResults { id, url } = &start[1] else {
        panic!()
    };
    let results = (0..6)
        .map(|n| format!("<article><h2><a href='https://site{n}.org/'>Site {n}</a></h2></article>"))
        .collect::<String>();
    let effects = s.handle(Input::Results {
        id: *id,
        result: Ok(doc(url.as_str(), &format!("<main>{results}</main>"))),
    });
    let next = effects
        .iter()
        .find_map(|e| match e {
            Effect::LoadResults { url, .. } => Some(url),
            _ => None,
        })
        .expect("a second page");
    assert_eq!(next.host_str(), Some("html.duckduckgo.com"));
    assert!(next.query_pairs().any(|(k, v)| k == "s" && v == "6"));
    assert!(next.query_pairs().any(|(k, v)| k == "q" && v == "nvidia"));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Emit {
            event: MapEvent::Destinations { more: true, .. },
            ..
        }
    )));
}

#[test]
fn top_up_appends_new_ids_without_restarting_glances() {
    let cfg = Config {
        engine: zephium_core::search::SearchEngine::Google,
        ..Config::default()
    };
    let (mut s, start) = Session::start(cfg, "best walking routes").unwrap();
    let Effect::LoadResults { id, url } = &start[1] else {
        panic!()
    };
    let effects = s.handle(Input::Results {
        id: *id,
        result: Ok(doc(url.as_str(), RESULT)),
    });
    let (id, next) = effects
        .iter()
        .find_map(|e| match e {
            Effect::LoadResults { id, url } => Some((*id, url)),
            _ => None,
        })
        .unwrap();
    let first = effects
        .iter()
        .find_map(|e| match e {
            Effect::Emit {
                event: MapEvent::Destinations { list, .. },
                ..
            } => Some(list),
            _ => None,
        })
        .unwrap();
    let page = RESULT.replace("acme.com", "newplace.net");
    let effects = s.handle(Input::Results {
        id,
        result: Ok(doc(next.as_str(), &page)),
    });
    let list = effects
        .iter()
        .find_map(|e| match e {
            Effect::Emit {
                event: MapEvent::Destinations { list, more: false },
                ..
            } => Some(list),
            _ => None,
        })
        .unwrap();
    assert_eq!(list.len(), first.len() + 1);
    assert_eq!(list[0].id, first[0].id);
    assert_eq!(list.last().unwrap().rank, first.len() as u8);
}

#[test]
fn backoff_stops_dispatch_to_that_host_and_a_truncated_glance_still_settles() {
    let html="<main><article><h2><a href='https://one.net/a'>First</a></h2></article><article><h2><a href='https://one.net/b'>Second</a></h2></article><article><h2><a href='https://two.org/c'>Third</a></h2></article></main>";
    let cfg = Config {
        destinations: true,
        ..cfg()
    };
    let (mut s, begin) = Session::start(cfg, "best walking routes").unwrap();
    let mut queue: VecDeque<_> = begin.into();
    let mut calls = Vec::new();
    let mut failed = Vec::new();
    let mut success = 0;
    while let Some(e) = queue.pop_front() {
        let id = e.id();
        let input = match e {
            Effect::LoadResults { url, .. } => Input::Results {
                id,
                result: Ok(doc(url.as_str(), html)),
            },
            Effect::Fetch { url, max_bytes, .. } => {
                calls.push((url.host_str().unwrap().to_owned(), url.path().to_owned()));
                if url.path() == "/robots.txt" {
                    Input::Fetch {
                        id,
                        result: Err(Failure::Missing),
                    }
                } else if url.host_str() == Some("one.net") {
                    Input::Fetch {
                        id,
                        result: Err(Failure::Backoff),
                    }
                } else {
                    assert_eq!(max_bytes, MAX_GLANCE_BYTES as u32);
                    Input::Fetch{id,result:Ok(FetchResult{final_url:url,content_type:"text/html".into(),charset:None,
                        bytes:b"<title>Walks</title><meta name='description' content='A quiet path by the river'>".to_vec(),truncated:true})}
                }
            }
            Effect::Emit {
                event: MapEvent::GlanceFailed { id, failure },
                ..
            } => {
                assert_eq!(failure, Failure::Backoff);
                failed.push(id);
                continue;
            }
            Effect::Emit {
                event: MapEvent::Glance { .. },
                ..
            } => {
                success += 1;
                continue;
            }
            Effect::Emit {
                event: MapEvent::End { stats, .. },
                ..
            } => {
                assert_eq!(
                    (
                        stats.destination.destinations,
                        stats.destination.glance_success,
                        stats.destination.declared_pictures
                    ),
                    (2, 1, 0)
                );
                continue;
            }
            Effect::Emit { .. } => continue,
            _ => panic!("unexpected destination work"),
        };
        queue.extend(s.handle(input));
    }
    assert_eq!(success, 1);
    assert_eq!(failed.len(), 1);
    assert_eq!(
        calls.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>(),
        ["/robots.txt", "/robots.txt", "/a", "/c"]
    );
}

#[test]
fn cached_glances_are_fresh_for_a_day_and_refreshed_for_a_week() {
    use std::sync::Arc;
    use zephium_map::{
        destinations::DestinationId,
        glance::{glance_at, Date, DateFact, Fact, Glance},
        robots::Robots,
    };
    struct Cache(u64, bool);
    impl DestinationCache for Cache {
        fn robots(&self, _: &str) -> Option<(u64, Robots)> {
            Some((self.0, Robots::unavailable(true)))
        }
        fn glance(&self, _: &DestinationId) -> Option<(u64, Glance)> {
            let mut glance = glance_at(
                &doc(
                    "https://one.net",
                    "<title>Cached</title><meta name=description content='Local text'>",
                ),
                self.0,
            );
            if self.1 {
                glance.text = Some("Our site is reader-supported.".into());
            }
            let date = Date::parse("2024-02-01", DateFact::Updated, self.0).unwrap();
            glance.facts.push(Fact::Date {
                which: DateFact::Updated,
                date,
            });
            Some((self.0, glance))
        }
        fn remember_robots(&self, _: &str, _: u64, _: &Robots) {}
        fn remember_glance(&self, _: &DestinationId, _: u64, _: &Glance) {}
    }
    let at = 1_735_689_600;
    for (age, disclosure) in [
        (0, false),
        (0, true),
        (MEMO_TTL - 1, false),
        (MEMO_TTL, false),
        (7 * MEMO_TTL - 1, false),
        (7 * MEMO_TTL, false),
    ] {
        let cfg = Config {
            destinations: true,
            now: at + age,
            ..cfg()
        };
        let (mut session, start) = Session::start(cfg, "best walking routes").unwrap();
        session.set_destination_cache(Some(Arc::new(Cache(at, disclosure))));
        let effects = session.handle(Input::Results {
            id: start[1].id(),
            result: Ok(doc(ENGINE, RESULT)),
        });
        assert_eq!(
            effects.iter().any(|e| matches!(
                e,
                Effect::Emit {
                    event: MapEvent::Glance { .. },
                    ..
                }
            )),
            !disclosure && age < 7 * MEMO_TTL
        );
        assert_eq!(
            effects.iter().any(|e| matches!(e, Effect::Fetch { .. })),
            disclosure || age >= MEMO_TTL
        );
        for effect in &effects {
            if let Effect::Emit {
                event: MapEvent::Glance { glance, .. },
                ..
            } = effect
            {
                assert_eq!(glance.published.as_ref().unwrap().as_str(), "2024-02-01");
                assert!(glance.facts.is_empty());
            }
        }
        if !disclosure && age < MEMO_TTL {
            // The engine's next page is read for more destinations; the map ends once it settles.
            let top_up = effects.iter().find_map(|e| match e {
                Effect::LoadResults { id, .. } => Some(*id),
                _ => None,
            });
            let effects = match top_up {
                Some(id) => session.handle(Input::Results {
                    id,
                    result: Err(Failure::Timeout),
                }),
                None => effects,
            };
            assert!(
                matches!(effects.last(),Some(Effect::Emit{event:MapEvent::End{stats,..},..}) if stats.destination.glance_success==1)
            );
        }
    }
}

#[test]
fn every_destination_receives_its_robots_and_glance_read() {
    let mut html = String::from(
        "<main><article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article>",
    );
    for i in 1..12 {
        html.push_str(&format!(
            "<article><h2><a href='https://journal{i}.net/story'>Source {i}</a></h2></article>"
        ));
    }
    html.push_str("</main>");
    let mut phases = Vec::new();
    let result = run(
        Config {
            destinations: true,
            ..Config::default()
        },
        "acme news",
        &html,
        |effect| {
            let Effect::Fetch { url, max_bytes, .. } = effect else {
                return None;
            };
            if matches!(
                url.path(),
                "/llms.txt" | "/sitemap.xml" | "/sitemap_index.xml"
            ) {
                return None;
            }
            let phase = if url.path() == "/robots.txt" {
                0
            } else if *max_bytes as usize == MAX_GLANCE_BYTES {
                1
            } else {
                2
            };
            phases.push(phase);
            None
        },
    );
    assert_eq!(result.stats.destination.destinations, 12);
    assert_eq!(phases.iter().filter(|&&p| p == 0).count(), 12);
    assert_eq!(phases.iter().filter(|&&p| p == 1).count(), 12);
    assert!(phases.is_sorted(), "{phases:?}");
}

#[test]
fn a_video_shows_its_still_without_a_read() {
    let html = "<main>\
        <article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article>\
        <article><h2><a href='https://www.youtube.com/watch?v=dQw4w9WgXcQ'>Workshop tour</a></h2></article>\
        <article><h2><a href='https://www.youtube.com/watch?v=bad'>Broken address</a></h2></article>\
        </main>";
    let mut fetched = Vec::new();
    let mut stills = Vec::new();
    run(
        Config {
            destinations: true,
            ..Config::default()
        },
        "acme workshop",
        html,
        |effect| {
            match effect {
                Effect::Fetch { url, .. } => fetched.push(url.clone()),
                Effect::Emit {
                    event: MapEvent::Glance { glance, .. },
                    ..
                } => stills.extend(glance.picture.clone()),
                _ => {}
            }
            None
        },
    );
    assert_eq!(
        stills.iter().map(|url| url.as_str()).collect::<Vec<_>>(),
        ["https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"]
    );
    assert!(fetched
        .iter()
        .all(|url| !url.as_str().contains("dQw4w9WgXcQ")));
}

const SPREAD_PAGE: &str = "<html><head><title>Garden journal</title></head><body>\
    <header><nav><a href='/'>Home</a><a href='/archive'>The whole archive of the journal</a></nav></header>\
    <main>\
      <article><h2><a href='/2026/roses'>Pruning old roses in winter</a></h2><p>Cut back to an outward bud and the plant opens into a cup that lets the air through.</p></article>\
      <article><h2><a href='https://shop.example.net/seeds'>Heirloom tomato seeds</a></h2></article>\
      <article><h2><a href='/2026/roses#comments'>12 comments</a></h2></article>\
      <article><h2><a href='https://mail.example.com/inbox/42'>Your saved replies</a></h2></article>\
      <article><h2><a href='https://example.org/reset?token=abc'>A link with a key in it</a></h2></article>\
      <article><h2><a href='/journal'>Read more</a></h2></article>\
      <article><h2><a href='/journal?sort=new'>The journal itself, newest first</a></h2></article>\
      <article><h2><a href='https://www.youtube.com/watch?v=dQw4w9WgXcQ'>A walk through the beds</a></h2></article>\
      <article><h2><a href='/2026/roses'>Pruning old roses (again)</a></h2></article>\
      <article><h2><a href='/2026/compost'>Composting in a small yard</a></h2></article>\
      <form role='search'><a href='/search/help'>How searching the journal works</a></form>\
    </main>\
    <footer><a href='/privacy'>Privacy</a></footer>\
    </body></html>";

/// A spread run to its end: the person's page from their screen, `stranger`
/// as the cookieless reader gets that page (landing at `lands`), every other read missing.
fn spread_run(page: &Url, stranger: Option<(&Url, &'static str)>) -> (Vec<String>, Vec<Url>, bool) {
    let (titles, fetched, ended, _) = spread_run_reading(page, stranger, &|_| None);
    (titles, fetched, ended)
}

/// As [`spread_run`], with `link` answering a link read as `(landed at, body)`;
/// also returns the ids of destinations that gained a glance.
fn spread_run_reading(
    page: &Url,
    stranger: Option<(&Url, &'static str)>,
    link: &dyn Fn(&Url) -> Option<(Url, &'static str)>,
) -> (
    Vec<String>,
    Vec<Url>,
    bool,
    Vec<destinations::DestinationId>,
) {
    let (mut session, effects) = Session::spread(
        Config {
            session_id: 7,
            ..Config::default()
        },
        page.clone(),
    )
    .unwrap();
    let mut queue: VecDeque<_> = effects.into();
    let mut titles = Vec::new();
    let mut fetched = Vec::new();
    let mut glanced = Vec::new();
    let mut ended = false;
    while let Some(effect) = queue.pop_front() {
        let id = effect.id();
        let input = match &effect {
            Effect::LoadResults { url, .. } => {
                assert_eq!(
                    url, page,
                    "the spread reads the person's page, never an engine"
                );
                Some(Input::Results {
                    id,
                    result: Ok(doc(page.as_str(), SPREAD_PAGE)),
                })
            }
            Effect::Fetch { url, .. } => {
                fetched.push(url.clone());
                let answer = match stranger {
                    Some((lands, body)) if url == page => Some((lands.clone(), body)),
                    _ => link(url),
                };
                Some(match answer {
                    Some((lands, body)) => response(id, &lands, "text/html", body),
                    None => Input::Fetch {
                        id,
                        result: Err(Failure::Missing),
                    },
                })
            }
            Effect::Emit {
                event: MapEvent::Destinations { list, .. },
                ..
            } => {
                titles = list.iter().map(|d| d.title.clone()).collect();
                None
            }
            Effect::Emit {
                event: MapEvent::Glance { id, .. },
                ..
            } => {
                glanced.push(id.clone());
                None
            }
            Effect::Emit {
                event: MapEvent::End { .. },
                ..
            } => {
                ended = true;
                None
            }
            _ => None,
        };
        if let Some(input) = input {
            queue.extend(session.handle(input));
        }
    }
    (titles, fetched, ended, glanced)
}

/// The journal as a stranger gets it: no saved replies, no compost post.
const STRANGER_PAGE: &str = "<html><head><title>Garden journal</title></head><body><main>\
      <article><h2><a href='/2026/roses'>Pruning old roses in winter</a></h2></article>\
      <article><h2><a href='https://shop.example.net/seeds'>Heirloom tomato seeds</a></h2></article>\
      <article><h2><a href='https://example.org/reset?token=abc'>A link with a key in it</a></h2></article>\
    </main></body></html>";

#[test]
fn a_spread_page_maps_its_own_links_and_reads_only_public_ones_a_stranger_sees() {
    let page = Url::parse("https://garden.example.com/journal").unwrap();
    let (titles, fetched, ended) = spread_run(&page, Some((&page, STRANGER_PAGE)));
    assert!(ended);
    assert_eq!(
        titles,
        [
            "Pruning old roses in winter",
            "Heirloom tomato seeds",
            "Your saved replies",
            "A link with a key in it",
            "A walk through the beds",
            "Composting in a small yard",
        ]
    );
    // The page itself is read once more, cookieless, as a stranger would get it.
    assert_eq!(fetched.iter().filter(|url| *url == &page).count(), 1);
    let read = |path: &str| fetched.iter().any(|url| url.as_str() == path);
    assert!(read("https://garden.example.com/2026/roses"));
    assert!(read("https://shop.example.net/seeds"));
    // Shown only to the person, or carrying a key: never read.
    assert!(!read("https://garden.example.com/2026/compost"));
    assert!(fetched
        .iter()
        .all(|url| url.host_str() != Some("mail.example.com")));
    assert!(fetched
        .iter()
        .all(|url| url.query().is_none_or(|q| !q.contains("token"))));
    assert!(fetched.iter().all(|url| !url.as_str().contains("youtube")));
}

#[test]
fn a_spread_reads_no_link_when_a_stranger_cannot_get_the_page() {
    let page = Url::parse("https://garden.example.com/journal").unwrap();
    // Missing for a stranger: only the page and its robots are asked for.
    let (titles, fetched, ended) = spread_run(&page, None);
    assert!(ended);
    assert_eq!(titles.len(), 6);
    assert!(fetched
        .iter()
        .all(|url| url.host_str() == page.host_str()
            && (url == &page || url.path() == "/robots.txt")));
    // Sent to a sign-in page instead: still nothing of the person's links is read.
    let login = Url::parse("https://garden.example.com/signin?next=journal").unwrap();
    let (_, fetched, ended) = spread_run(&page, Some((&login, STRANGER_PAGE)));
    assert!(ended);
    assert!(fetched
        .iter()
        .all(|url| url == &page || url.path() == "/robots.txt"));
}

#[test]
fn a_spread_link_that_lands_somewhere_private_gains_nothing() {
    const ROSES: &str = "<html><head><title>Pruning old roses</title>\
        <meta name='description' content='Cut back to an outward bud in late winter.'></head>\
        <body><main><p>Cut back to an outward bud in late winter.</p></main></body></html>";
    let page = Url::parse("https://garden.example.com/journal").unwrap();
    let roses = |landed: &'static str| {
        move |url: &Url| (url.path() == "/2026/roses").then(|| (Url::parse(landed).unwrap(), ROSES))
    };
    let (_, _, _, screen) = spread_run_reading(&page, Some((&page, STRANGER_PAGE)), &|_| None);
    let (_, _, ended, glanced) = spread_run_reading(
        &page,
        Some((&page, STRANGER_PAGE)),
        &roses("https://garden.example.com/2026/roses"),
    );
    assert!(ended);
    assert_eq!(glanced.len(), screen.len() + 1, "a public landing is read");
    for landed in [
        "https://garden.example.com/account/roses",
        "https://garden.example.com/2026/roses?token=abc",
        "http://garden.example.com/2026/roses",
    ] {
        let (_, _, ended, glanced) =
            spread_run_reading(&page, Some((&page, STRANGER_PAGE)), &roses(landed));
        assert!(ended, "{landed}");
        assert_eq!(glanced, screen, "{landed}");
    }
}

#[test]
fn a_spread_of_a_private_looking_page_stays_local_cards_and_fetches_nothing() {
    for address in [
        "https://garden.example.com/account/journal",
        "https://garden.example.com/journal?session=abc",
        "https://accounts.example.com/journal",
    ] {
        let page = Url::parse(address).unwrap();
        let (titles, fetched, ended) = spread_run(&page, Some((&page, STRANGER_PAGE)));
        assert!(ended, "{address}");
        assert!(!titles.is_empty(), "{address}");
        assert!(fetched.is_empty(), "{address}: {fetched:?}");
    }
}

#[test]
fn a_spread_refuses_a_page_that_is_not_public_https() {
    for page in ["http://garden.example.com/", "file:///etc/hosts"] {
        assert!(Session::spread(Config::default(), Url::parse(page).unwrap()).is_err());
    }
}

#[test]
fn a_spread_page_with_little_in_its_body_reads_its_menus_too() {
    let page = Url::parse("https://garden.example.com/").unwrap();
    let doc = doc(
        page.as_str(),
        "<header><nav><a href='/roses'>Roses through the year</a><a href='/tools'>Tools we use</a></nav></header><main><a href='/about-the-garden'>About the garden and its keepers</a></main>",
    );
    let layer = zephium_map::spread::links(&doc, &page);
    assert_eq!(layer.organic.len(), 3);
    assert_eq!(layer.organic[0].title, "Roses through the year");
}
