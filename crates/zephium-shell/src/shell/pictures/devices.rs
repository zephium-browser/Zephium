use super::*;
use std::sync::Arc;
use zephium_core::{
    ids::ItemId,
    ports::engine::{CaptureDeviceState::*, MediaCaptureState, NavigationPresentationId},
};
use zephium_host::profiles::{LinkSource, ProfileAsk};

pub(super) fn capture(shots: &mut Shots, count: usize) -> anyhow::Result<()> {
    field::pages(shots)?;
    let first = shots.bench.update(|s, _, cx| {
        let ids: Vec<_> = s.cards().iter().map(|c| c.id).take(count).collect();
        let names = [
            "Studio",
            "Production review with a very long name that reaches past the edge of the menu",
            "Calls",
            "Rehearsal",
            "Screen test",
        ];
        for (i, &card) in ids.iter().enumerate() {
            let (camera, microphone, screen) = [
                (Active, Muted, None),
                (None, Active, Active),
                (Muted, Active, Unknown),
                (None, None, Muted),
                (None, None, Unverified),
            ][i];
            let devices = MediaCaptureState {
                camera,
                microphone,
                screen,
                ..Default::default()
            };
            let navigation = NavigationPresentationId::from_raw(i as u64 + 1);
            let page = zephium_host::contract::PageState {
                capture: devices,
                capture_navigation: Some(navigation),
                url: s.store.address(card).unwrap_or_default().into(),
                ..Default::default()
            };
            Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).pages)
                .cards
                .insert(card, Arc::new(page));
            s.board
                .borrow_mut()
                .devices
                .insert(card, capture::signs(devices));
            s.services.sample.push(capture::Entry {
                card,
                item: ItemId::generate(),
                navigation,
                scope: s.store.scope().0,
                app: Option::None,
                name: names[i].into(),
                site: "studio.example".to_owned(),
                devices,
            });
        }
        cx.notify();
        ids[0]
    })?;
    shots.take("cards")?;
    shots.bench.update(|s, w, cx| s.open_card(first, w, cx))?;
    shots.take("page")?;
    if count == 1 {
        for (i, access) in [
            ask::Access::Camera,
            ask::Access::Microphone,
            ask::Access::CameraAndMicrophone,
            ask::Access::Location,
            ask::Access::Notifications,
            ask::Access::Clipboard,
        ]
        .into_iter()
        .enumerate()
        {
            shots.bench.update(|s, w, cx| {
                s.ask(
                    first,
                    1,
                    "studio.example".into(),
                    ask::Question::Access(access),
                    w,
                    cx,
                )
            })?;
            shots.take(&format!("question-{i}"))?;
            if matches!(access, ask::Access::Clipboard) {
                shots.bench.update(|s, _, cx| s.withdraw(first, 1, cx))?;
                continue;
            }
            shots.bench.update(|s, _, cx| {
                if let Some(a) = s.asking.last_mut() {
                    a.remember = true
                }
                cx.notify()
            })?;
            shots.take(&format!("remember-{i}"))?;
            shots.bench.update(|s, _, cx| s.withdraw(first, 1, cx))?;
        }
    }
    shots.bench.update(|s, _, cx| {
        s.services.show_sample += 1;
        cx.notify()
    })?;
    shots.take("menu")
}

/// A file nobody is known to have asked for, for each reason.
pub(super) fn files(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    let card = shots.bench.update(|s, _, _| s.cards()[0].id)?;
    shots.bench.update(|s, w, cx| s.open_card(card, w, cx))?;
    for (name, why) in [
        ("itself", ask::Why::ByItself),
        ("another", ask::Why::Another),
        ("unsure", ask::Why::Unsure),
    ] {
        shots.bench.update(|s, w, cx| {
            let question = ask::Question::Download {
                name: "journal.txt".into(),
                size: Option::None,
                why,
            };
            s.ask(card, 1, "studio.example".into(), question, w, cx)
        })?;
        shots.take(name)?;
        shots.bench.update(|s, _, cx| s.withdraw(card, 1, cx))?;
    }
    Ok(())
}

pub(super) fn profiles(shots: &mut Shots) -> anyhow::Result<()> {
    let app = LinkSource::App {
        bundle: "example.mail".into(),
        name: "Mail".into(),
    };
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        s.enqueue(m::Ask::Profiles(ProfileAsk::Create("Work".into())));
    })?;
    shots
        .bench
        .settle(|_| true, |s| s.profile_name().is_some())?;
    for (name, moved) in [("opened", false), ("remember", true)] {
        shots.bench.update(|s, _, cx| {
            s.open_link(
                zephium_host::launch::Target::Page("https://studio.example/".parse().unwrap()),
                Some(app.clone()),
                moved.then(|| tokio::sync::oneshot::channel().0),
                s.store.state.profiles.value.clone(),
                cx,
            )
        })?;
        shots
            .bench
            .settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
        shots.take(name)?;
    }
    for source in [app, LinkSource::Site("studio.example".into())] {
        shots
            .bench
            .update(|s, _, _| s.enqueue(m::Ask::Profiles(ProfileAsk::RememberLink(source))))?;
        shots
            .bench
            .settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
    }
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_settings(places::SettingsGroup::Account, cx)
    })?;
    shots.take("settings")
}
