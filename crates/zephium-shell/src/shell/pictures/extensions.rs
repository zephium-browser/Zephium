//! The question an extension asks on its page in the store.
//!
//! `ZEPHIUM_ICONS` names a directory with a picture for each of them.

use std::sync::Arc;

use super::*;
use zephium_core::ids::ExtensionInstallId;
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
        s.store_picture_of(page, id);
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
