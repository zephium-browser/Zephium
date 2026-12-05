use super::*;
use zephium_core::profiles::{ProfileAvatar, ProfileAvatarStyle};

fn browsed() -> (Shell, Arc<FakeEngine>, Screen, Arc<FakeStore>) {
    let store = Arc::new(FakeStore::default());
    let (mut shell, engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    (shell, engine, screen, store)
}

fn window_profile(shell: &Shell) -> ProfileId {
    shell.windows.focused().unwrap().profile
}

fn symbol(color: u8, symbol: u8) -> ProfileAvatar {
    ProfileAvatar {
        style: ProfileAvatarStyle::Symbol,
        color,
        symbol,
        revision: 0,
    }
}

fn create(shell: &mut Shell, name: &str) -> ProfileId {
    let before: Vec<_> = shell.profiles.iter().map(|profile| profile.id).collect();
    let created = shell.handle_operation(Command::CreateProfile {
        name: name.into(),
        avatar: symbol(2, 5),
        photo: None,
        switch: false,
    });
    assert_eq!(created.outcome, OperationOutcome::Applied);
    shell
        .profiles
        .iter()
        .map(|profile| profile.id)
        .find(|id| !before.contains(id))
        .expect("a new profile")
}

#[test]
fn a_created_profile_is_named_registered_and_drawn() {
    let (mut shell, _engine, _screen, store) = browsed();
    let work = create(&mut shell, "  Work \n");

    let profile = shell.profiles.get(work).unwrap();
    assert_eq!(profile.name, "Work");
    assert_eq!(profile.kind, ProfileKind::Named);
    assert!(shell.spaces.first_for(work).is_some());
    assert!(shell.blocker.profiles.contains_key(&work));
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert!(saved.profiles.iter().any(|persisted| persisted.id == work));
    assert!(saved.spaces.iter().any(|space| space.profile == work));
    assert_eq!(
        store
            .avatars
            .lock()
            .unwrap()
            .last()
            .map(|(id, avatar, _)| (*id, *avatar)),
        Some((
            work,
            ProfileAvatar {
                revision: 1,
                ..symbol(2, 5)
            }
        ))
    );
    let view = shell.profiles_view().unwrap();
    assert_eq!(view.profiles.len(), 2);
    assert_eq!(
        view.current.as_deref(),
        Some(&*window_profile(&shell).to_string())
    );
    assert_eq!(view.profiles[1].name, "Work");
    assert_eq!(view.profiles[1].avatar.symbol, 5);

    for (name, avatar, photo) in [
        (" ", symbol(0, 0), None),
        ("Bad colour", symbol(10, 0), None),
        ("Bad symbol", symbol(0, 16), None),
        (
            "Photo without bytes",
            ProfileAvatar {
                style: ProfileAvatarStyle::Photo,
                ..symbol(0, 0)
            },
            None,
        ),
        (
            "Bytes without photo",
            symbol(0, 0),
            Some(Arc::new(vec![1; 8])),
        ),
    ] {
        let refused = shell.handle_operation(Command::CreateProfile {
            name: name.into(),
            avatar,
            photo,
            switch: true,
        });
        assert_eq!(refused.outcome, OperationOutcome::Rejected, "{name}");
    }
    assert_eq!(shell.profiles.iter().count(), 2);
}

#[test]
fn switching_shows_the_other_profile_and_returns_to_where_it_left() {
    let (mut shell, engine, screen, store) = browsed();
    let personal = window_profile(&shell);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "personal.example");
    let work = create(&mut shell, "Work");

    let switched = shell.handle_operation(Command::SwitchProfile(work));
    assert_ne!(switched.outcome, OperationOutcome::Rejected);
    assert_eq!(window_profile(&shell), work);
    let opened = active_id(&screen);
    assert_ne!(opened, first);
    assert_eq!(shell.profile_of_item(opened), Some(work));
    assert!(matches!(
        shell.partition_of(opened),
        Partition::Persistent(owner) if owner == work
    ));
    assert!(engine.calls().contains(&format!("close {first}")));
    assert_eq!(last(&screen).profile.unwrap().id, work.to_string());
    shell.persist();
    let saved = store.saved.lock().unwrap().clone().unwrap();
    let active_space = saved.active_space.unwrap();
    assert!(saved
        .spaces
        .iter()
        .any(|space| space.id == active_space && space.profile == work));

    let again = shell.handle_operation(Command::SwitchProfile(work));
    assert_eq!(again.outcome, OperationOutcome::NoOp);

    shell.handle_operation(Command::SwitchProfile(personal));
    assert_eq!(window_profile(&shell), personal);
    assert_eq!(active_id(&screen), first);
    assert!(shell.filtered_session_for_profile_deletion(work).is_some());
}

#[test]
fn a_profile_tombstone_clears_only_that_profiles_destination_entries() {
    let destination = "https://start.example/";
    let (mut shell, _, screen, _) = browsed();
    shell.handle(Command::SetAppSetting {
        key: "tabs.new-page".into(),
        value: destination.into(),
    });
    shell.handle(Command::Open);
    let personal_tab = active_id(&screen);
    commit_url(&mut shell, personal_tab, destination);
    present_committed(&mut shell, personal_tab, destination);
    let personal = window_profile(&shell);
    let work = create(&mut shell, "Work");
    shell.handle_operation(Command::SwitchProfile(work));
    let work_tab = active_id(&screen);
    assert_eq!(shell.profile_of_item(work_tab), Some(work));
    commit_url(&mut shell, work_tab, destination);
    present_committed(&mut shell, work_tab, destination);
    shell.handle_operation(Command::SwitchProfile(personal));
    assert_eq!(window_profile(&shell), personal);
    assert!(shell.new_tab_destinations.contains_key(&personal_tab));
    assert!(shell.new_tab_destinations.contains_key(&work_tab));

    shell.apply_profile_tombstone(work);

    assert!(shell.items.tab(work_tab).is_none());
    assert!(!shell.new_tab_destinations.contains_key(&work_tab));
    assert_eq!(
        shell
            .new_tab_destinations
            .get(&personal_tab)
            .map(url::Url::as_str),
        Some(destination)
    );
}

#[test]
fn switching_from_a_private_window_leaves_private_first() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let personal = window_profile(&shell);
    let work = create(&mut shell, "Work");
    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(shell.private_shown());
    assert!(shell.profiles_view().unwrap().private);
    assert_eq!(
        shell.profiles_view().unwrap().current,
        Some(personal.to_string())
    );

    shell.handle_operation(Command::SwitchProfile(work));
    assert!(!shell.private_shown());
    assert_eq!(window_profile(&shell), work);
    assert!(shell
        .profiles_view()
        .unwrap()
        .profiles
        .iter()
        .all(|entry| entry.kind != zephium_ipc::ProfileKindView::Incognito));
}

#[test]
fn any_profile_can_be_renamed_and_redrawn_with_a_photo() {
    let (mut shell, _engine, _screen, store) = browsed();
    let work = create(&mut shell, "Work");

    let renamed = shell.handle_operation(Command::RenameProfile {
        profile: work,
        name: "Studio".into(),
    });
    assert_eq!(renamed.outcome, OperationOutcome::Applied);
    assert_eq!(shell.profiles.get(work).unwrap().name, "Studio");
    let cleared = shell.handle_operation(Command::RenameProfile {
        profile: work,
        name: "\u{200f} ".into(),
    });
    assert_eq!(cleared.outcome, OperationOutcome::Rejected);

    let photo = Arc::new(vec![7_u8; 2048]);
    let drawn = shell.handle_operation(Command::SetProfileAvatar {
        profile: work,
        avatar: ProfileAvatar {
            style: ProfileAvatarStyle::Photo,
            ..symbol(0, 0)
        },
        photo: Some(photo.clone()),
    });
    assert_eq!(drawn.outcome, OperationOutcome::Applied);
    let avatar = shell.profile_avatar(work);
    assert_eq!(avatar.style, ProfileAvatarStyle::Photo);
    assert_eq!(avatar.revision, 2);
    let (reply, served) = std::sync::mpsc::sync_channel(1);
    shell.handle(Command::ProfileAvatarPhoto {
        profile: work,
        reply,
    });
    assert_eq!(served.recv().unwrap().as_ref(), Some(&*photo));

    let same = shell.handle_operation(Command::SetProfileAvatar {
        profile: work,
        avatar: symbol(4, 1),
        photo: None,
    });
    assert_eq!(same.outcome, OperationOutcome::Applied);
    let unchanged = shell.handle_operation(Command::SetProfileAvatar {
        profile: work,
        avatar: symbol(4, 1),
        photo: None,
    });
    assert_eq!(unchanged.outcome, OperationOutcome::NoOp);
    let (reply, served) = std::sync::mpsc::sync_channel(1);
    shell.handle(Command::ProfileAvatarPhoto {
        profile: work,
        reply,
    });
    assert_eq!(served.recv().unwrap(), None);
    assert_eq!(store.avatars.lock().unwrap().len(), 3);
}

#[test]
fn creating_from_the_sidebar_also_switches_to_the_new_profile() {
    let (mut shell, _engine, screen, _store) = browsed();
    let personal = window_profile(&shell);
    let created = shell.handle_operation(Command::CreateProfile {
        name: "School".into(),
        avatar: symbol(3, 9),
        photo: None,
        switch: true,
    });
    assert_ne!(created.outcome, OperationOutcome::Rejected);
    let school = window_profile(&shell);
    assert_ne!(school, personal);
    assert_eq!(shell.profiles.get(school).unwrap().name, "School");
    assert_eq!(shell.profile_of_item(active_id(&screen)), Some(school));
    assert_eq!(
        shell.profiles_view().unwrap().current,
        Some(school.to_string())
    );
}

#[test]
fn next_and_previous_profile_cycle_the_roster() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let first = window_profile(&shell);
    shell.handle(Command::Run("profile.next".into()));
    assert_eq!(window_profile(&shell), first);
    let second = create(&mut shell, "Studio");
    let third = create(&mut shell, "School");
    shell.handle(Command::Run("profile.next".into()));
    assert_eq!(window_profile(&shell), second);
    shell.handle(Command::Run("profile.next".into()));
    assert_eq!(window_profile(&shell), third);
    shell.handle(Command::Run("profile.next".into()));
    assert_eq!(window_profile(&shell), first);
    shell.handle(Command::Run("profile.previous".into()));
    assert_eq!(window_profile(&shell), third);
    shell.handle(Command::Run("profile.previous".into()));
    assert_eq!(window_profile(&shell), second);
    shell.handle(Command::Run("profile.previous".into()));
    assert_eq!(window_profile(&shell), first);
}

fn window_space(shell: &Shell) -> SpaceId {
    shell.windows.focused().unwrap().space
}

fn space_step(shell: &mut Shell, step: i8) -> OperationDisposition {
    shell.handle_operation(Command::Space(Box::new(crate::SpaceCommand::Step(step))))
}

fn add_space(shell: &mut Shell, name: &str) -> SpaceId {
    let created = shell.handle_operation(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: name.into(),
        look: zephium_core::spaces::SpaceLook::default(),
    })));
    assert_ne!(created.outcome, OperationOutcome::Rejected);
    window_space(shell)
}

fn spaces_across_profiles(shell: &mut Shell, on: bool) {
    shell.handle(Command::SetAppSetting {
        key: "tabs.spaces-across-profiles".into(),
        value: on.to_string(),
    });
}

#[test]
fn space_steps_stay_in_the_profile_unless_every_profile_is_one_row() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let personal = window_profile(&shell);
    add_space(&mut shell, "Music");
    let music = window_space(&shell);
    create(&mut shell, "Studio");

    let end = space_step(&mut shell, 1);
    assert_eq!(end.outcome, OperationOutcome::NoOp);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, music)
    );

    spaces_across_profiles(&mut shell, true);
    spaces_across_profiles(&mut shell, false);
    let still = space_step(&mut shell, 1);
    assert_eq!(still.outcome, OperationOutcome::NoOp);
    assert_eq!(window_profile(&shell), personal);
}

#[test]
fn space_steps_carry_on_into_the_neighbouring_profile_at_its_nearest_space() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let personal = window_profile(&shell);
    let home = window_space(&shell);
    let music = add_space(&mut shell, "Music");
    let studio = create(&mut shell, "Studio");
    let studio_space = shell.spaces.first_for(studio).expect("a space of its own");
    spaces_across_profiles(&mut shell, true);

    // Past Personal's last space: Studio, the next profile.
    let crossed = space_step(&mut shell, 1);
    assert_ne!(crossed.outcome, OperationOutcome::Rejected);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (studio, studio_space)
    );

    // The row ends with the last profile: it does not wrap around.
    let end = space_step(&mut shell, 1);
    assert_eq!(end.outcome, OperationOutcome::NoOp);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (studio, studio_space)
    );

    // Back into Personal at its last space, and on through it.
    space_step(&mut shell, -1);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, music)
    );
    space_step(&mut shell, -1);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, home)
    );

    // Nor does it wrap before the first profile.
    let start = space_step(&mut shell, -1);
    assert_eq!(start.outcome, OperationOutcome::NoOp);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, home)
    );

    // A step lands on the nearest space, not the one a profile last showed:
    // Personal was left on Home, yet back from Studio is Music.
    shell.handle(Command::Run("profile.next".into()));
    assert_eq!(window_profile(&shell), studio);
    space_step(&mut shell, -1);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, music)
    );
}

#[test]
fn space_steps_across_profiles_pass_over_private_windows() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let personal = window_profile(&shell);
    let home = window_space(&shell);
    shell.handle(Command::Run("window.newPrivate".into()));
    let private = window_profile(&shell);
    assert!(shell.incognito_profile(private));
    shell.handle(Command::Run("window.showRegular".into()));
    assert!(!shell.private_shown());
    let studio = create(&mut shell, "Studio");
    let studio_space = shell.spaces.first_for(studio).expect("a space of its own");
    // The private profile stands between the two in roster order.
    let order: Vec<_> = shell.profiles.iter().map(|profile| profile.id).collect();
    let at = |id| order.iter().position(|profile| *profile == id).unwrap();
    assert!(at(personal) < at(private) && at(private) < at(studio));
    spaces_across_profiles(&mut shell, true);

    space_step(&mut shell, 1);
    assert!(!shell.private_shown());
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (studio, studio_space)
    );
    space_step(&mut shell, -1);
    assert!(!shell.private_shown());
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (personal, home)
    );
}

#[test]
fn space_steps_across_profiles_wait_for_browse_to_return() {
    let (mut shell, _engine, chrome, screen) = setup_with_async_chrome();
    shell.handle(Command::Bootstrap);
    let personal = window_profile(&shell);
    let studio = create(&mut shell, "Studio");
    let nearest = shell.spaces.first_for(studio).expect("a space of its own");
    // Studio was last shown on a later space, not the one a step lands on.
    shell.handle(Command::Run("profile.next".into()));
    let later = add_space(&mut shell, "Later");
    shell.handle(Command::Run("profile.previous".into()));
    assert_eq!(window_profile(&shell), personal);
    assert_eq!(shell.remembered_space(studio), Some(later));
    spaces_across_profiles(&mut shell, true);

    let page = active_id(&screen);
    shell.handle(Command::Navigate {
        id: page,
        input: "example.com".into(),
    });
    shell.handle(Command::Engine(EngineEvent::UrlChanged {
        id: page,
        url: "https://example.com/".into(),
    }));
    present_committed(&mut shell, page, "https://example.com/");
    shell.handle(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));

    // Behind Settings the whole step waits, and nothing is remembered yet.
    let waiting = space_step(&mut shell, 1);
    assert_eq!(waiting.outcome, OperationOutcome::Deferred);
    assert_eq!(window_profile(&shell), personal);
    assert_eq!(shell.remembered_space(studio), Some(later));
    assert!(matches!(
        shell.browser_after_return.as_deref(),
        Some(Command::Space(command)) if matches!(**command, crate::SpaceCommand::Step(1))
    ));

    // A return that is refused leaves Studio's last space as it was.
    let (revision, _) = chrome.complete_browser_return(false);
    shell.browser_chrome_restored(revision, false);
    assert_eq!(window_profile(&shell), personal);
    assert_eq!(shell.remembered_space(studio), Some(later));

    // Once Browse is back, the step lands on Studio's nearest space.
    space_step(&mut shell, 1);
    let (revision, _) = chrome.complete_browser_return(true);
    shell.browser_chrome_restored(revision, true);
    assert_eq!(shell.active_browser_page(), None);
    assert_eq!(
        (window_profile(&shell), window_space(&shell)),
        (studio, nearest)
    );
}

#[test]
fn space_steps_across_profiles_need_another_profile() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let personal = window_profile(&shell);
    let home = window_space(&shell);
    spaces_across_profiles(&mut shell, true);
    for step in [1, -1] {
        let alone = space_step(&mut shell, step);
        assert_eq!(alone.outcome, OperationOutcome::NoOp);
        assert_eq!(
            (window_profile(&shell), window_space(&shell)),
            (personal, home)
        );
    }
}

#[test]
fn profile_steps_accumulate_while_browser_return_is_pending() {
    let (mut shell, _engine, chrome, screen) = setup_with_async_chrome();
    shell.handle(Command::Bootstrap);
    let first = window_profile(&shell);
    let second = create(&mut shell, "Studio");
    let third = create(&mut shell, "School");
    let page = active_id(&screen);
    shell.handle(Command::Navigate {
        id: page,
        input: "example.com".into(),
    });
    shell.handle(Command::Engine(EngineEvent::UrlChanged {
        id: page,
        url: "https://example.com/".into(),
    }));
    present_committed(&mut shell, page, "https://example.com/");
    shell.handle(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));

    for target in [second, third] {
        let result = shell.handle_operation(Command::Run("profile.next".into()));
        assert_eq!(result.outcome, OperationOutcome::Deferred);
        assert_eq!(window_profile(&shell), first);
        assert!(matches!(
            shell.browser_after_return.as_deref(),
            Some(Command::SwitchProfile(queued)) if *queued == target
        ));
    }

    let (revision, _) = chrome.complete_browser_return(true);
    shell.browser_chrome_restored(revision, true);
    assert_eq!(window_profile(&shell), third);
    assert_eq!(shell.active_browser_page(), None);
    assert!(shell.browser_after_return.is_none());
}

#[test]
fn profile_steps_require_a_focused_window() {
    let (mut shell, _engine, _screen) = setup();
    for forward in [true, false] {
        let result = shell.operation_step_profile(forward);
        assert_eq!(result.outcome, OperationOutcome::Rejected);
        assert_eq!(result.reason, OperationReason::NoFocusedWindow);
    }
}

#[test]
fn profile_steps_reject_an_unrostered_current_profile() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let current = window_profile(&shell);
    shell.profiles.remove(current).unwrap();
    for forward in [true, false] {
        let result = shell.operation_step_profile(forward);
        assert_eq!(result.outcome, OperationOutcome::Rejected);
        assert_eq!(result.reason, OperationReason::InvalidScope);
        assert_eq!(window_profile(&shell), current);
    }
}

#[test]
fn profile_steps_leave_private_without_cycling_through_incognito() {
    let (mut shell, _engine, _screen, _store) = browsed();
    let first = window_profile(&shell);
    let second = create(&mut shell, "Studio");
    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(shell.private_shown());
    shell.handle(Command::Run("profile.next".into()));
    assert!(!shell.private_shown());
    assert_eq!(window_profile(&shell), second);
    shell.handle(Command::Run("profile.previous".into()));
    assert_eq!(window_profile(&shell), first);
}
