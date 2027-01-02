//! Settings, every group of them.

use super::*;
use crate::shell::places::SettingsGroup as Group;

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    for (name, group) in [
        ("general", Group::General),
        ("account", Group::Account),
        ("look", Group::Look),
        ("passwords", Group::Passwords),
        ("search", Group::Search),
        ("privacy", Group::Privacy),
        ("sites", Group::Sites),
        ("agent", Group::Agent),
        ("connections", Group::Connections),
        ("extensions", Group::Extensions),
        ("keys", Group::Keys),
        ("about", Group::About),
    ] {
        shots.bench.update(|s, _, cx| s.show_settings(group, cx))?;
        shots.rest()?;
        shots.take(name)?;
    }
    sites(shots)?;
    account(shots)?;
    skills(shots)?;
    for (name, words) in [
        ("find-sleep", "sleep"),
        ("find-many", "history"),
        ("find-none", "sandwich"),
    ] {
        shots
            .bench
            .update(|s, w, cx| s.find_setting(words, w, cx))?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| {
        s.find_setting("", w, cx);
        s.show_settings(Group::Keys, cx);
        s.change_keys("tab.new", w, cx);
    })?;
    shots.take("keys-listening")?;
    shots.bench.update(|s, w, cx| {
        s.land_setting(
            Group::General,
            "sleep after minutes time performance",
            w,
            cx,
        )
    })?;
    shots.film("landed", 6)?;
    shots.take("landed")?;
    Ok(())
}

/// What a system says whose known holes are open: in the bell, and here.
pub(super) fn behind(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::places::{system_is, Panel};
    use zephium_core::{behind::Behind, macos, webview2};
    field::pages(shots)?;
    tools::page(shots)?;
    let old = webview2::WebView2Version::stable(157, 0, 4341, 46);
    let (old, due) = webview2::assess_runtime(&old.to_string(), u64::MAX)?;
    for (name, is) in [
        ("macos", macos::behind("27.2.1", "27.2", "1", "1")),
        ("safari", macos::behind("15.8.5", "27.2", "1", "1")),
        ("sonoma", macos::behind("14.8.10", "26.6.1", "1", "1")),
        ("restart", macos::behind("15.8.5", "27.3.1", "2", "1")),
        ("webview2", webview2::behind(old, due)),
    ] {
        let is: Option<Behind> = is;
        shots.bench.update(|s, _, cx| {
            s.show_panel(None::<Panel>, cx);
            system_is(is, cx);
            s.show_bell(cx);
        })?;
        shots.rest()?;
        shots.take(&format!("{name}-bell"))?;
        shots
            .bench
            .update(|s, _, cx| s.show_settings(Group::About, cx))?;
        shots.rest()?;
        shots.take(&format!("{name}-about"))?;
    }
    Ok(())
}

/// The switch for pictures of documents, for every answer to the system.
pub(super) fn allowed(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::launcher::remember;
    use zephium_host::folders::{Answers, Folder};
    let answers = |yes: &[Folder], no: &[Folder]| Answers {
        yes: yes.to_vec(),
        no: no.to_vec(),
    };
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::General, cx);
    })?;
    shots.rest()?;
    for (name, answers) in [
        ("off", Answers::default()),
        ("on", answers(&Folder::ALL, &[])),
        ("some", answers(&Folder::ALL[1..], &Folder::ALL[..1])),
        ("refused", answers(&[], &Folder::ALL)),
    ] {
        shots.bench.update(|s, w, cx| {
            remember(cx, Some("/Users/maya".into()), answers, |_| true);
            let words = "launcher show pictures of documents preview thumbnail files pdf desktop downloads folders";
            s.land_setting(Group::General, words, w, cx);
        })?;
        shots.rest()?;
        shots.bench.cx.advance_clock(Duration::from_secs(3));
        shots.take(name)?;
    }
    Ok(())
}

/// The keys over every app as they can stand, and what is said about the
/// clipboard. No key is taken, and the clipboard is one of its own.
pub(super) fn everywhere(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::launcher::{made_clips, pretend, show, Stands};
    use zephium_host::own_keys::{OwnKey, CLIPBOARD, LAUNCHER};
    let own = |of: &str, name: &str, keys: &str| OwnKey {
        keys: keys.into(),
        of: of.into(),
        name: name.into(),
        url: None,
        whose: None,
        gone: false,
    };
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::Keys, cx);
    })?;
    shots.rest()?;
    shots.take("a-deaf")?;
    shots.bench.update(|_, _, cx| {
        let _ = pretend(cx, vec![], |_, _| {});
        cx.notify();
    })?;
    shots.take("a-none")?;
    let table = vec![
        own(LAUNCHER, "Launcher", "Alt+Space"),
        own(CLIPBOARD, "Clipboard", "Cmd+Shift+R"),
        own("do:note.new", "New note", "Cmd+Alt+N"),
        own("do:task.new", "New task", "Cmd+Alt+T"),
        own("app:made.music", "Music", "Cmd+Alt+M"),
        own("room:one", "Trip to the coast", "Cmd+Alt+1"),
        own("note:one", "Packing for the coast", "Cmd+Alt+P"),
        own("page:one", "Ferry times", "Cmd+Alt+F"),
    ];
    shots.bench.update(|_, _, cx| {
        let _ = pretend(cx, table, |_, _| {});
        show("do:task.new", Stands::Waiting, cx);
        show(CLIPBOARD, Stands::Proven, cx);
        show("page:one", Stands::Refused, cx);
        show("note:one", Stands::Gone, cx);
        cx.notify();
    })?;
    shots.take("b-table")?;
    // Over the row of a program.
    let whole = shots.bench.update(|_, w, _| w.viewport_size())?;
    shots.point(gpui::point(whole.width * 0.6, whole.height * 0.55))?;
    shots.take("b-pointed")?;
    shots.point(gpui::Point::default())?;
    shots.bench.update(|s, w, cx| {
        s.give_everywhere("do:tool.tasks", w, cx);
    })?;
    shots.take("c-listening")?;
    shots.bench.update(|s, _, cx| {
        s.hear_everywhere("Cmd+Alt+M", cx);
    })?;
    shots.take("d-taken")?;
    shots.bench.update(|s, w, cx| {
        s.give_everywhere("do:tool.tasks", w, cx);
        s.hear_everywhere("Cmd+C", cx);
    })?;
    shots.take("d-never")?;
    let desk = PathBuf::from(std::env::var("ZEPHIUM_DESK").unwrap_or_default());
    for (name, on) in [("e-off", false), ("f-on", true)] {
        shots.bench.update(|s, w, cx| {
            made_clips(&desk, on, cx);
            s.show_settings(Group::Privacy, cx);
            s.find_setting("clipboard", w, cx);
        })?;
        shots.take(name)?;
    }
    Ok(())
}

/// Sites that were asked about before, and one of them unfolded.
fn sites(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::blocker::BlockerSite;
    use zephium_core::browsing_data::EngineSite;
    use zephium_core::permissions::{
        PageOrigin, RememberedPagePermission as Decision, SitePermission,
        SitePermissionKind as Kind,
    };
    shots.bench.update(|s, _, cx| {
        s.show_settings(Group::Sites, cx);
        s.pretend(
            |frame| {
                let mut sites = (*frame.sites.value).clone();
                let given = |site: &str, kind, decision, scheme: Option<&str>| SitePermission {
                    origin: PageOrigin::parse_exact(&format!("https://{site}")).unwrap(),
                    kind,
                    decision,
                    scheme: scheme.map(str::to_owned),
                };
                sites.grants = vec![
                    given("meet.google.com", Kind::Camera, Decision::Allow, None),
                    given("meet.google.com", Kind::Microphone, Decision::Allow, None),
                    given("www.theguardian.com", Kind::Notifications, Decision::Deny, None),
                    given("maps.apple.com", Kind::Geolocation, Decision::Allow, None),
                    given("zoom.us", Kind::AppLinks, Decision::Allow, Some("zoommtg")),
                    given(
                        "a-very-long-name-for-a-booking-portal.city-of-frankfurt-am-main.example.com",
                        Kind::Popups,
                        Decision::Allow,
                        None,
                    ),
                ]
                .into();
                sites.exceptions = ["www.theguardian.com", "arstechnica.com"]
                    .map(|site| BlockerSite::from_url(&format!("https://{site}/")).unwrap())
                    .into();
                let stored = ["figma.com", "github.com", "news.ycombinator.com"];
                let stored = stored.map(|name| EngineSite {
                    name: name.into(),
                    cookies: true,
                    storage: true,
                });
                sites.stored = Some((stored.into(), false));
                frame.sites = std::sync::Arc::new(zephium_host::owner::State {
                    revision: frame.sites.revision,
                    value: std::sync::Arc::new(sites),
                    error: None,
                });
            },
            cx,
        );
    })?;
    shots.take("sites-many")?;
    shots
        .bench
        .update(|s, _, cx| s.look_at_one_site("meet.google.com", cx))?;
    shots.take("sites-one")
}

/// Somebody signed in, what could not be read, and a model of one's own.
/// The skills: read, and written in.
fn skills(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.show_settings(Group::Agent, cx))?;
    shots.rest()?;
    shots
        .bench
        .update(|s, w, cx| s.find_setting("skills", w, cx))?;
    for (name, writes) in [("skill-read", false), ("skill-written", true)] {
        shots
            .bench
            .update(|s, w, cx| s.show_skill("Compare and choose", writes, w, cx))?;
        shots.rest()?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| s.find_setting("", w, cx))
}

/// A picture of somebody, as the service sends one.
fn face() -> Option<std::sync::Arc<Vec<u8>>> {
    let picture = image::RgbImage::from_fn(256, 256, |x, y| {
        let (dx, dy) = (x as i32 - 128, y as i32 - 104);
        match (
            dx * dx + dy * dy < 46 * 46,
            dx * dx + (dy - 150) * (dy - 150) < 96 * 96,
        ) {
            (true, _) => image::Rgb([236, 201, 176]),
            (_, true) => image::Rgb([64, 92, 120]),
            _ => image::Rgb([196, (170 + y / 5) as u8, 140]),
        }
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    let written = picture.write_to(&mut bytes, image::ImageFormat::Png);
    written.ok()?;
    Some(std::sync::Arc::new(bytes.into_inner()))
}

fn account(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_host::settings::{
        account::{Device, Summary, Used},
        provider::Here,
    };
    let device = |id: &str, name: &str, current| Device {
        id: id.into(),
        name: name.into(),
        current,
    };
    let person = |name: &str, devices| Summary {
        id: "person".into(),
        person: name.into(),
        email: "jona.lindqvist@example.com".into(),
        plan: Some("Zephium Pro".into()),
        usage: Some(Used {
            used: "12.40".into(),
            total: Some("40".into()),
            part: Some(0.31),
            until: "2027-01-16T00:00:00Z".parse().ok(),
            extra: Some("6.50".into()),
            today: Some("1.20".into()),
            limit: Some(5),
            ..Used::default()
        }),
        picture: face(),
        devices,
        billing: true,
        paid: true,
    };
    let devices = vec![
        device("1", "Zephium on macOS", true),
        device("2", "Zephium on Windows", false),
        device("3", "Zephium on macOS", false),
    ];
    shots.bench.update(|s, _, cx| {
        s.show_settings(Group::Account, cx);
        s.pretend_account(
            Some(person("Jona Lindqvist", Some(devices))),
            None,
            None,
            vec![],
            cx,
        )
    })?;
    shots.take("account-in")?;
    let why = Some("Your account couldn’t be reached. Check your connection.");
    shots
        .bench
        .update(|s, _, cx| s.pretend_account(Some(person("", None)), why, None, vec![], cx))?;
    shots.take("account-stale")?;
    shots
        .bench
        .update(|s, _, cx| s.pretend_account(None, why, None, vec![], cx))?;
    shots.take("account-offline")?;
    let models = ["qwen3-coder:30b", "gpt-oss:20b", "llama3.3:70b"];
    let here = || {
        vec![Here {
            name: "Ollama",
            base: "http://localhost:11434/v1",
            models: models.map(str::to_owned).into(),
        }]
    };
    shots.bench.update(|s, _, cx| {
        s.show_settings(Group::Connections, cx);
        s.pretend_account(
            None,
            None,
            Some("qwen3-coder:30b · http://localhost:11434/v1"),
            vec![],
            cx,
        )
    })?;
    shots.take("connections-own")?;
    shots.bench.update(|s, w, cx| {
        s.pretend_account(None, None, None, here(), cx);
        s.connect_a_model(w, cx)
    })?;
    shots.take("connections-form")?;
    use zephium_core::work::model::WorkModelProvider as Service;
    use zephium_host::settings::services::Offer;
    let offers = |names: &[&str]| {
        let offer = |name: &&str| Offer {
            id: format!(":own/anthropic/{}", name.to_lowercase().replace(' ', "-")),
            name: (*name).into(),
            recommended: false,
        };
        names.iter().map(offer).collect::<Vec<_>>()
    };
    let names = [
        "Claude Opus 5",
        "Claude Sonnet 5",
        "Claude Haiku 5",
        "Claude Opus 4.8",
        "Claude Sonnet 4.6",
        "Claude Haiku 4.5",
        "Claude Opus 4.6",
        "Claude Opus 4.5",
        "Claude Sonnet 4.5",
        "Claude Opus 4.1",
    ];
    for (name, unfold) in [("connections-keys", false), ("connections-models", true)] {
        shots.bench.update(|s, w, cx| {
            s.show_settings(Group::Connections, cx);
            s.pretend_account(None, None, None, vec![], cx);
            let held = vec![
                (Service::Anthropic, Some(Ok(offers(&names)))),
                (Service::OpenAi, None),
                (
                    Service::Google,
                    Some(Err("This key was refused. Copy it once more.")),
                ),
            ];
            s.pretend_services(held, unfold, w, cx);
        })?;
        shots.take(name)?;
    }
    shots.bench.update(|s, w, cx| {
        s.pretend_services(vec![(Service::Anthropic, None)], false, w, cx);
        s.write_key(Service::OpenAi, w, cx);
    })?;
    shots.take("connections-key")?;
    shots
        .bench
        .update(|s, w, cx| s.pretend_services(vec![], false, w, cx))?;
    shots.bench.update(|s, _, cx| {
        s.pretend_account(None, None, None, vec![], cx);
        s.show_settings(Group::Agent, cx)
    })
}

/// Who does the work, in each of its states and on the way between them.
pub(super) fn faces(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::creature::{Kin, State};
    use zephium_core::preferences::{Preference as P, PreferenceValue as V};
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::Agent, cx)
    })?;
    shots.take("wakes")?;
    for kin in Kin::all() {
        shots.bench.update(|s, _, cx| {
            s.pretend(
                |frame| {
                    let mut settings = frame.settings.value.as_ref().clone();
                    settings
                        .values
                        .insert(P::Character, V::Text(kin.id().into()));
                    frame.settings = std::sync::Arc::new(zephium_host::owner::State {
                        revision: frame.settings.revision,
                        value: std::sync::Arc::new(settings),
                        error: None,
                    });
                },
                cx,
            )
        })?;
        for state in State::ALL {
            shots.bench.update(|s, _, cx| s.pose(state, true, cx))?;
            shots.take(&format!("{}-{state:?}", kin.id()).to_lowercase())?;
        }
    }
    Ok(())
}

/// One of them going through all it can do, as often as a screen draws.
pub(super) fn moves(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::creature::State;
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::Agent, cx)
    })?;
    shots.rest()?;
    let all = [
        State::Reads,
        State::Asks,
        State::Found,
        State::Sleeps,
        State::Rests,
    ];
    for (n, state) in all.into_iter().enumerate() {
        shots.bench.update(|s, _, cx| s.pose(state, false, cx))?;
        shots.film_every(&format!("{n}"), 110, Duration::from_secs(1) / 60)?;
    }
    Ok(())
}

/// The same window in looks a person might make, light and dark.
pub(super) fn looks(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_ui::recipe::*;
    let plain = ORIGINAL;
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    let made = [
        ("plain", plain),
        (
            "warm",
            Recipe {
                tint: Some([28, 60]),
                custom: Some([0xC2, 0x5A, 0x3C]),
                face: Face::Serif,
                ..plain
            },
        ),
        (
            "sea",
            Recipe {
                tint: Some([205, 100]),
                accent: Accent::Honey,
                corners: Corners::ALL[0],
                density: Density::ALL[0],
                ..plain
            },
        ),
        (
            "rose",
            Recipe {
                tint: Some([340, 72]),
                accent: Accent::Moss,
                text: *Type::ALL.last().unwrap_or(&plain.text),
                ..plain
            },
        ),
    ];
    for (name, recipe) in made {
        shots.bench.update(|s, _, cx| {
            s.show_settings(Group::Look, cx);
            s.try_look(recipe, cx)
        })?;
        shots.take(&format!("made-{name}"))?;
        shots.bench.update(|s, w, cx| {
            s.land_setting(
                Group::Look,
                "font font typeface type serif mono system geist geist system serif mono",
                w,
                cx,
            )
        })?;
        shots.take(&format!("made-{name}-low"))?;
    }
    shots.bench.update(|s, _, cx| s.try_look(plain, cx))
}

pub(super) fn passwords(shots: &mut Shots) -> anyhow::Result<()> {
    shots.rest()?;
    use std::sync::Arc;
    use zephium_core::sign_in::SignInSite;
    use zephium_host::passwords::{Counts, Lock, Login, Passwords};
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::Passwords, cx);
        Arc::make_mut(&mut s.store.state).credentials =
            Arc::new(zephium_host::credentials::Credentials {
                revision: 1,
                passkeys: zephium_host::credentials::Passkeys::MissingEntitlement,
                manual_fill: true,
            });
    })?;
    shots.take("empty")?;
    let list = |long: bool| {
        let mut rows = Vec::new();
        for (site, name) in [
            ("https://bookshop.example", "Camille"),
            ("https://studio.example", "alex@example.org"),
            ("https://id.example", ""),
        ] {
            rows.push(Login {
                variant: None,
                id: rows.len() as u64 + 1,
                site: SignInSite::parse(site).unwrap(),
                name: name.into(),
                used: 0,
            });
        }
        if long {
            let origin =
                "https://sign-in.international-research-and-development.department.example:8443";
            let name = "a-long-account-name-for-a-shared-library@international-research-and-development.department.example";
            rows.insert(
                0,
                Login {
                    variant: None,
                    id: 4,
                    site: SignInSite::parse(origin).unwrap(),
                    name: name.into(),
                    used: 0,
                },
            );
        }
        Passwords {
            lock: Lock::Open,
            logins: rows.into(),
            ..Default::default()
        }
    };
    for (name, long) in [("ordinary", false), ("long", true)] {
        shots.bench.update(|s, _, cx| {
            s.pretend(
                |frame| {
                    frame.passwords = Arc::new(zephium_host::owner::State {
                        revision: 1,
                        value: Arc::new(list(long)),
                        error: None,
                    });
                },
                cx,
            )
        })?;
        shots.take(name)?;
    }
    shots.bench.update(|s, _, _| {
        s.picture_password_file(Some(Counts {
            new: 124,
            same: 27,
            different: 8,
            unreadable: 2,
            newer: 3,
            older: 1,
        }))
    })?;
    shots.take("review")?;
    shots
        .bench
        .update(|s, _, _| s.picture_password_file(None))?;
    shots.take("done")?;
    for n in [300, 10_000] {
        let logins = sample_logins(n);
        shots
            .bench
            .update(|s, _, cx| s.sample_passwords(logins, cx))?;
        shots.take(&n.to_string())?;
    }
    shots
        .bench
        .update(|s, w, cx| s.sample_password_search("user09999", w, cx))?;
    shots.take("found")
}

fn sample_logins(count: usize) -> std::sync::Arc<[zephium_host::passwords::Login]> {
    (0..count)
        .map(|i| zephium_host::passwords::Login {
            id: i as u64 + 1,
            variant: None,
            used: 0,
            site: zephium_core::sign_in::SignInSite::parse(&format!("https://shop{i:05}.example"))
                .unwrap(),
            name: format!("user{i:05}@example.org"),
        })
        .collect()
}

impl Shell {
    fn sample_passwords(
        &mut self,
        logins: std::sync::Arc<[zephium_host::passwords::Login]>,
        cx: &mut Context<Self>,
    ) {
        use std::sync::Arc;
        use zephium_host::passwords::{Lock, Passwords};
        self.pretend(
            |frame| {
                frame.passwords = Arc::new(zephium_host::owner::State {
                    revision: 2,
                    value: Arc::new(Passwords {
                        lock: Lock::Open,
                        logins,
                        ..Default::default()
                    }),
                    error: None,
                });
            },
            cx,
        )
    }
}

#[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
#[test]
#[ignore = "measure the password list with synthetic accounts"]
fn password_list_cost() -> anyhow::Result<()> {
    use crate::shell::check::memory;
    use std::time::Instant;
    let draw = |b: &mut Bench| {
        b.cx.update_window(b.window, |_, w, cx| {
            w.simulate_next_frame(cx);
            w.refresh();
            w.draw(cx).clear(cx);
        })
    };
    for n in [300, 10_000] {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| {
                s.skip_start();
                s.set_travel(Duration::ZERO, cx);
                s.show_settings(Group::Passwords, cx);
            })?;
            b.settle(|_| true, |s| s.everyday.view.is_some())?;
            draw(b)?;
            memory::sample("empty", 1);
            let logins = sample_logins(n);
            memory::sample("accounts", 1);
            let start = Instant::now();
            b.update(|s, _, cx| s.sample_passwords(logins, cx))?;
            draw(b)?;
            let open = start.elapsed();
            memory::sample("open", 1);
            let scroll = b.read(Shell::sample_password_scroll);
            assert!(scroll.bounds_for_item(1).is_some());
            let mut times = Vec::new();
            for _ in 0..100 {
                let start = Instant::now();
                scroll.scroll_by(zephium_ui::tokens::size::table_row());
                draw(b)?;
                times.push(start.elapsed());
            }
            times.sort();
            memory::sample("scrolled", 1);
            assert!(scroll.logical_scroll_top().item_ix > 2);
            scroll.scroll_to_end();
            draw(b)?;
            assert!(scroll.bounds_for_item(n + 1).is_some());
            let q = format!("user{:05}", n - 1);
            let start = Instant::now();
            b.update(|s, w, cx| s.sample_password_search(&q, w, cx))?;
            draw(b)?;
            let search = start.elapsed();
            assert_eq!(scroll.item_count(), 3);
            assert!(scroll.bounds_for_item(2).is_some());
            println!(
                "{n} rows, open {open:?}, scroll p50 {:?}, p95 {:?}, last match {search:?}",
                times[49], times[94]
            );
            Ok(())
        })?;
    }
    Ok(())
}
