//! Settings, every group of them.

use super::*;
use crate::shell::places::SettingsGroup as Group;
use zephium_host::contract::Ask;
use zephium_host::settings::SettingChange;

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

/// The keys over every app as they can stand, and what is said about the
/// clipboard. No key is taken, and the clipboard is one of its own.
pub(super) fn everywhere(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::launcher::{made_clips, pretend, show, Stands};
    use zephium_core::commands::{CLIPBOARD, LAUNCHER, LAUNCHER_KEYS};
    let bind = |command: &str, keys: &str| {
        Ask::Set(SettingChange::Bind {
            command: command.into(),
            accelerator: Some(keys.into()),
            replace: None,
        })
    };
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.show_settings(Group::Keys, cx);
    })?;
    shots.rest()?;
    shots
        .bench
        .update(|s, w, cx| s.find_setting("over any app", w, cx))?;
    shots.take("a-deaf")?;
    shots.bench.update(|_, _, cx| {
        let _ = pretend(cx, |_, _| {});
        cx.notify();
    })?;
    shots.take("a-none")?;
    shots.bench.update(|s, _, cx| {
        s.browse(bind(LAUNCHER, LAUNCHER_KEYS), cx);
        s.browse(bind(CLIPBOARD, "CmdOrCtrl+Alt+V"), cx);
    })?;
    for (name, stands) in [
        ("b-waiting", Stands::Waiting),
        ("c-proven", Stands::Proven),
        ("d-refused", Stands::Refused),
    ] {
        shots.rest()?;
        shots.bench.update(|_, _, cx| {
            show(LAUNCHER, stands, cx);
            show(CLIPBOARD, Stands::Proven, cx);
            cx.notify();
        })?;
        shots.take(name)?;
    }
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
fn account(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_host::settings::{
        account::{Device, Summary},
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
        usage: Some("12.40 of 40.00 credits used from your current allowance.".into()),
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
