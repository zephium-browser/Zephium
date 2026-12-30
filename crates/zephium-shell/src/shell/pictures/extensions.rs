//! The question an extension asks on its page in the store.
//!
//! `ZEPHIUM_ICONS` names a directory with a picture for each of them.

use std::sync::Arc;

use super::*;
use anyhow::Context as _;
use gpui::{px, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
use zephium_core::extensions::*;
use zephium_core::ids::{ExtensionInstallId, ItemId, ProfileId};
use zephium_host::{contract::PageState, extensions::*};

fn icon(name: &str) -> Option<PathBuf> {
    std::env::var_os("ZEPHIUM_ICONS").map(|dir| PathBuf::from(dir).join(format!("{name}.png")))
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

fn asks(id: &str, name: &str, picture: &str, may: &[&str], not: &[&str]) -> Extensions {
    Extensions {
        review: Some(Review {
            ticket: ExtensionInstallId::generate(),
            name: name.into(),
            version: "1.0".into(),
            signed: true,
            replaces: false,
            warnings: words(may),
            added: Vec::new(),
            limitations: words(not),
            hosts: Vec::new(),
            permissions: Vec::new(),
            id: id.into(),
            icon: icon(picture),
        }),
        ..Default::default()
    }
}

/// The store's page of `id` in front, with `now` as what the profile has.
fn ask(shots: &mut Shots, step: &str, id: &str, now: Extensions) -> anyhow::Result<()> {
    let page = shots.bench.read(|s| s.cards()[0].id);
    shots.bench.update(|s, _, cx| {
        let pages = &mut Arc::make_mut(&mut s.store.state).pages;
        let state = PageState {
            url: format!("https://chromewebstore.google.com/detail/{id}"),
            ..Default::default()
        };
        Arc::make_mut(pages).cards.insert(page, Arc::new(state));
        let mut view = (*s.store.link.latest()).clone();
        view.extensions = Arc::new(zephium_host::owner::State {
            revision: 1,
            value: Arc::new(now),
            error: None,
        });
        s.everyday.view = Some(Arc::new(view));
        s.store_picture_of(Some(page), id);
        cx.notify();
    })?;
    shots.take(step)
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.open_page(
            "https://chromewebstore.google.com/".into(),
            crate::model::Origin::Field,
        );
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() == 1 && s.waiting_edits.borrow().is_empty(),
    )?;
    let page = shots.bench.read(|s| s.cards()[0].id);
    shots.bench.update(|s, w, cx| s.show_page(page, w, cx))?;
    let vault = "nngceckbapebfimnlniiiahkandclblb";
    let may = [
        "Read and change all your data on all websites",
        "Read data you copy and paste",
        "Modify data you copy and paste",
        "Display notifications",
    ];
    let not = ["Can only change password and autofill privacy settings"];
    ask(
        shots,
        "many",
        vault,
        asks(vault, "Bitwarden Password Manager", "vault", &may, &not),
    )?;
    let tab = "chphlpgkkbolifaimnlloiipkdnihall";
    ask(
        shots,
        "nothing",
        tab,
        asks(tab, "OneTab", "onetab", &[], &[]),
    )
}

fn one(id: &str, name: &str, picture: &str, change: impl FnOnce(&mut Extension)) -> Extension {
    let mut one = Extension {
        id: id.into(),
        install: ExtensionInstallId::generate(),
        name: name.into(),
        version: "4.9.112".into(),
        enabled: true,
        pinned: false,
        options: Some("chrome-extension://x/options.html".into()),
        access: SiteAccess::All,
        hosts: words(&["<all_urls>"]),
        permissions: Vec::new(),
        held: None,
        warnings: words(&["Read and change all your data on all websites"]),
        limitations: Vec::new(),
        shortcuts: Vec::new(),
        icon: icon(picture),
        description: String::new(),
        sideloaded: false,
        running: true,
        failure: None,
    };
    change(&mut one);
    one
}

/// As it is for someone who has used them for a while.
fn installed() -> Vec<Extension> {
    vec![
        one(
            "nngceckbapebfimnlniiiahkandclblb",
            "Bitwarden Password Manager",
            "vault",
            |e| {
                e.pinned = true;
                e.description =
                    "At home, at work, or on the go, Bitwarden easily secures all your \
                             passwords, passkeys, and sensitive information."
                        .into();
                e.warnings = words(&[
                    "Read and change all your data on all websites",
                    "Read data you copy and paste",
                    "Modify data you copy and paste",
                    "Display notifications",
                ]);
                e.limitations = words(&["Can only change password and autofill privacy settings"]);
                e.shortcuts = [
                    ("Its button", "⇧⌘Y"),
                    ("Fill in the last used login", "⇧⌘L"),
                    ("Make a new password", "⇧⌘9"),
                ]
                .map(|(what, keys)| (what.into(), keys.into()))
                .into();
            },
        ),
        one(
            "eimadpbcbfnmbkopoojfekhnkhdbieeh",
            "Dark Reader",
            "dark",
            |e| {
                e.pinned = true;
                e.access = SiteAccess::Sites {
                    sites: words(&["github.com", "news.ycombinator.com"]),
                };
                e.description = "Dark mode for every website. Take care of your eyes.".into();
            },
        ),
        one(
            "kbfnbcaeplbcioakkpcpgfkobkghlhen",
            "Grammarly",
            "grammarly",
            |e| e.held = Some("14.2".into()),
        ),
        one(
            "aapbdbdomjkkjkaonfhkkikfgjllcleb",
            "Google Translate",
            "translate",
            |e| e.access = SiteAccess::Click,
        ),
        one(
            "dhdgffkkebhmkfjojejmpbldmpobfkfo",
            "Tampermonkey",
            "tampermonkey",
            |e| e.limitations = words(&["Scripts you add to it don’t run yet"]),
        ),
        one(
            "chphlpgkkbolifaimnlloiipkdnihall",
            "OneTab",
            "onetab",
            |e| {
                e.hosts.clear();
                e.warnings.clear();
                e.running = false;
                e.failure = Some("Its files changed on disk.".into());
            },
        ),
        one(
            "dbepggeogbaibhgnhhndojpepiihcmeb",
            "Vimium",
            "vimium",
            |e| {
                e.enabled = false;
                e.running = false;
            },
        ),
    ]
}

fn have(s: &mut Shell, all: Arc<Extensions>) {
    let mut view = (*s.store.link.latest()).clone();
    view.extensions = Arc::new(zephium_host::owner::State {
        revision: 1,
        value: all,
        error: None,
    });
    s.everyday.view = Some(Arc::new(view));
}

fn place(
    shots: &mut Shots,
    step: &str,
    all: &Arc<Extensions>,
    open: Option<usize>,
) -> anyhow::Result<()> {
    let all = all.clone();
    shots.bench.update(|s, w, cx| {
        have(s, all.clone());
        s.extensions_changed(&all.installed, w, cx);
        let weights = all.installed.iter().zip([220, 50, 110, 40, 60]);
        s.everyday.added.weights = weights.map(|(e, mb)| (e.install, mb)).collect();
        s.show_extension(open.map(|n| all.installed[n].install), cx);
        cx.notify();
    })?;
    shots.take(step)
}

pub(super) fn places(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    let none = Arc::new(Extensions::default());
    place(shots, "none", &none, None)?;
    let all = Arc::new(Extensions {
        installed: installed(),
        ..Default::default()
    });
    place(shots, "all", &all, None)?;
    place(shots, "open", &all, Some(0))?;
    place(shots, "some", &all, Some(1))?;
    place(shots, "scripts", &all, Some(4))?;
    place(shots, "failed", &all, Some(5))?;
    in_the_bar(shots, &all)?;
    questions(shots, all)
}

/// In the card beside a page.
pub(super) fn beside(shots: &mut Shots) -> anyhow::Result<()> {
    super::library::ready(shots)?;
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        let of = crate::model::Origin::Field;
        s.open_page("https://github.com/zed-industries/zed".into(), of);
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() == 1 && s.waiting_edits.borrow().is_empty(),
    )?;
    let page = shots.bench.read(|s| s.cards()[0].id);
    shots.bench.update(|s, w, cx| s.show_page(page, w, cx))?;
    shots.rest()?;
    let all = Arc::new(Extensions {
        installed: installed(),
        ..Default::default()
    });
    let give = |shots: &mut Shots, all: &Arc<Extensions>, open: Option<usize>| {
        shots.bench.update(|s, w, cx| {
            have(s, all.clone());
            s.extensions_changed(&all.installed, w, cx);
            let weights = all.installed.iter().zip([220, 50, 110, 40, 60]);
            s.everyday.added.weights = weights.map(|(e, mb)| (e.install, mb)).collect();
            s.everyday.added.open = open.map(|n| all.installed[n].install);
            s.bring(crate::shell::places::Panel::Extensions, cx);
        })
    };
    give(shots, &Arc::default(), None)?;
    shots.take("0-none")?;
    give(shots, &all, None)?;
    shots.take("1-list")?;
    shots.point(gpui::point(200., 200.).map(gpui::Pixels::from))?;
    shots.take("2-hover")?;
    for (step, open) in [("3-open", 0), ("4-some", 1), ("5-failed", 5)] {
        give(shots, &all, Some(open))?;
        shots.take(step)?;
    }
    Ok(())
}

/// A press of the button `at`, where it was drawn.
fn press(shots: &mut Shots, at: usize, button: MouseButton) -> anyhow::Result<()> {
    let at = shots.bench.read(|s| s.services.anchors[at].1.get());
    let at = at.context("not drawn")?;
    let b = &mut *shots.bench;
    b.cx.update_window(b.window, |_, w, cx| {
        let position = gpui::point(
            px((at.x + at.width / 2.) as f32),
            px((at.y + at.height / 2.) as f32),
        );
        let down = MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseDown(down), cx);
        w.dispatch_event(PlatformInput::MouseUp(up), cx);
    })?;
    Ok(())
}

fn in_the_bar(shots: &mut Shots, all: &Arc<Extensions>) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.show_panel(None, cx);
        let of = crate::model::Origin::Field;
        s.open_page("https://github.com/zed-industries/zed".into(), of);
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() == 1 && s.waiting_edits.borrow().is_empty(),
    )?;
    let page = shots.bench.read(|s| s.cards()[0].id);
    shots.bench.update(|s, w, cx| s.show_page(page, w, cx))?;
    shots.rest()?;
    let (profile, tab) = (ProfileId::generate(), ItemId::generate());
    let actions = all.installed.iter().filter(|e| e.running).map(|e| {
        let first = ExtensionRuntimeGeneration::INITIAL;
        ExtensionActionState::new(
            ExtensionRuntimeInstance::new(profile, e.install, first),
            ExtensionActionScope::Tab(tab),
            ExtensionActionRevision::INITIAL,
            &e.name,
            if e.name == "Bitwarden Password Manager" {
                "2"
            } else {
                ""
            },
            None,
            true,
            true,
            false,
        )
    });
    let actions = actions.collect::<Result<Vec<_>, _>>();
    let actions = actions.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let first = ExtensionBrowserSurfaceGeneration::INITIAL;
    let now = ExtensionActionSnapshot::new(profile, tab, first, actions);
    let now = now.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let now = Arc::new(now);
    let give = |shots: &mut Shots| {
        let (now, all) = (now.clone(), all.clone());
        shots.bench.update(|s, w, cx| {
            have(s, all.clone());
            s.extensions_changed(&all.installed, w, cx);
            s.services.actions = Some(now);
            cx.notify();
        })
    };
    give(shots)?;
    shots.take("bar")?;
    press(shots, 0, MouseButton::Left)?;
    shots.take("list")?;
    press(shots, 0, MouseButton::Left)?;
    shots.rest()?;
    press(shots, 1, MouseButton::Right)?;
    shots.take("menu")?;
    shots.bench.update(|s, _, cx| {
        s.menu = None;
        cx.notify();
    })
}

/// The questions that come over the place.
fn questions(shots: &mut Shots, all: Arc<Extensions>) -> anyhow::Result<()> {
    let vault = (all.installed[0].id.clone(), all.installed[0].install);
    let checker = all.installed[2].id.clone();
    let ask = |shots: &mut Shots, step: &str, id: &str, review: Review| {
        let now = Arc::new(Extensions {
            installed: installed(),
            review: Some(review),
            ..Default::default()
        });
        place(shots, step, &now, None)?;
        shots.bench.update(|s, _, cx| {
            have(s, now);
            s.store_picture_of(None, id);
            cx.notify();
        })?;
        shots.take(step)
    };
    let review = |id: &str, name: &str, picture: &str, may: &[&str]| {
        asks(id, name, picture, may, &[]).review.unwrap()
    };
    let every = "Read and change all your data on all websites";
    let mut more = review(&checker, "Grammarly", "grammarly", &[every]);
    more.replaces = true;
    more.version = "14.2".into();
    more.added = words(&["Read data you copy and paste"]);
    ask(shots, "update", &checker, more)?;
    let ublock = "ddkjiahejlhfcafbddmgiahcphecmpfh";
    let blocks = review(ublock, "uBlock Origin Lite", "ubol", &[every]);
    ask(shots, "blocker", ublock, blocks)?;
    let mut file = review(
        "abcdefghijklmnopabcdefghijklmnop",
        "Quiet video",
        "",
        &[every],
    );
    file.signed = false;
    file.icon = None;
    ask(shots, "file", "abcdefghijklmnopabcdefghijklmnop", file)?;
    place(shots, "again", &all, None)?;
    shots.bench.update(|s, _, cx| {
        s.store_answer(false, cx);
        s.show_extension(Some(vault.1), cx);
        s.ask_remove(vault.0, vault.1, cx);
    })?;
    shots.take("remove")
}
