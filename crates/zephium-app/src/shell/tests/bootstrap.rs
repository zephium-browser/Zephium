use super::*;

#[test]
fn first_run_profile_is_persisted_before_profile_scoped_management_is_exposed() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, _screen) = setup_with(store.clone());

    shell.handle(Command::Bootstrap);

    assert!(shell.bootstrapped);
    let focused = shell.windows.focused().unwrap();
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert!(saved
        .profiles
        .iter()
        .any(|profile| profile.id == focused.profile));
    assert!(saved
        .spaces
        .iter()
        .any(|space| space.id == focused.space && space.profile == focused.profile));
}

#[test]
fn startup_profile_creates_a_named_profile_without_replacing_the_default() {
    let store = Arc::new(FakeStore::default());
    let (mut initial, _, screen) = setup_with(store.clone());
    initial.handle(Command::Bootstrap);
    let default = initial.profiles.default_profile().unwrap();
    navigate_and_commit(&mut initial, active_id(&screen), "example.com");
    initial.persist();
    let default_before = store.saved.lock().unwrap().clone().unwrap();

    let (mut shell, _, _) = setup_with(store.clone());
    shell.handle(Command::SelectStartupProfile("Work".into()));
    shell.handle(Command::Bootstrap);

    let focused = shell.windows.focused().unwrap();
    assert_ne!(focused.profile, default);
    assert_eq!(shell.profiles.get(focused.profile).unwrap().name, "Work");
    assert_eq!(
        shell.profiles.get(focused.profile).unwrap().kind,
        ProfileKind::Named
    );
    assert_eq!(
        shell.profiles.get(default).unwrap().kind,
        ProfileKind::Default
    );
    let saved = store.saved.lock().unwrap().clone().unwrap();
    assert!(saved
        .profiles
        .iter()
        .any(|profile| profile.id == focused.profile));
    assert!(saved.profiles.iter().any(|profile| profile.id == default));
    let default_scope = |state: &zephium_core::session::SessionState| {
        let spaces: Vec<_> = state
            .spaces
            .iter()
            .filter(|space| space.profile == default)
            .cloned()
            .collect();
        let ids: std::collections::HashSet<_> = spaces.iter().map(|space| space.id).collect();
        let items: Vec<_> = state
            .items
            .iter()
            .filter(|item| match item.placement {
                Placement::Favorites { space } | Placement::Space { space, .. } => {
                    ids.contains(&space)
                }
                Placement::Mini { .. } => false,
            })
            .cloned()
            .collect();
        (spaces, items)
    };
    assert_eq!(default_scope(&saved), default_scope(&default_before));
}

#[test]
fn startup_profile_selects_existing_profile_without_changing_default_registry_entry() {
    let store = Arc::new(FakeStore::default());
    let (mut first, _, _) = setup_with(store.clone());
    first.handle(Command::Bootstrap);
    let default = first.profiles.default_profile().unwrap();
    assert_eq!(
        first
            .operation_create_profile(
                "Work",
                zephium_core::profiles::ProfileAvatar::initial(ProfileId::from(800)),
                None,
                false,
            )
            .outcome,
        OperationOutcome::Applied
    );
    first.persist();

    let (mut restarted, _, _) = setup_with(store);
    restarted.handle(Command::SelectStartupProfile("Work".into()));
    restarted.handle(Command::Bootstrap);

    let focused = restarted.windows.focused().unwrap();
    assert_eq!(
        restarted.profiles.get(focused.profile).unwrap().name,
        "Work"
    );
    assert_eq!(restarted.profiles.default_profile(), Some(default));
}

#[test]
fn invalid_startup_profile_name_does_not_select_a_malformed_profile() {
    let (mut shell, _, _) = setup_with(Arc::new(FakeStore::default()));
    shell.handle(Command::SelectStartupProfile("  ".into()));
    shell.handle(Command::Bootstrap);

    let focused = shell.windows.focused().unwrap();
    assert_eq!(
        shell.profiles.get(focused.profile).unwrap().kind,
        ProfileKind::Default
    );
    assert_eq!(shell.profiles.iter().count(), 1);
}

#[test]
fn startup_profile_reports_store_flush_failure() {
    let store = Arc::new(FakeStore::default());
    *store.flush_result.lock().unwrap() = Some(false);
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (mut shell, _, _, _) = setup_with_operation_log_and_failure(
        store,
        Box::new({
            let failures = failures.clone();
            move |failure| failures.lock().unwrap().push(failure)
        }),
    );

    shell.handle(Command::SelectStartupProfile("Work".into()));
    shell.handle(Command::Bootstrap);

    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    shell.handle(Command::Bootstrap);
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
}

#[test]
fn startup_profile_creation_rolls_back_when_blocker_profile_initialization_fails() {
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (mut shell, _, _, _) = setup_with_operation_log_and_failure(
        Arc::new(FakeStore::default()),
        Box::new({
            let failures = failures.clone();
            move |failure| failures.lock().unwrap().push(failure)
        }),
    );
    for index in 0..zephium_core::session::MAX_SESSION_PROFILES - 1 {
        assert!(shell
            .blocker
            .initialize_new_profile(ProfileId::from(index as u128 + 10_000)));
    }
    shell.handle(Command::SelectStartupProfile("Work".into()));

    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert_eq!(shell.profiles.iter().count(), 1);
    assert!(!shell.profiles.iter().any(|profile| profile.name == "Work"));
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
    shell.handle(Command::Bootstrap);
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
}

#[test]
fn startup_profile_creation_rolls_back_when_no_space_id_can_be_inserted() {
    let store = Arc::new(FakeStore::default());
    let profile = ProfileId::from(10_000);
    let spaces: Vec<_> = (0..zephium_core::session::MAX_SESSION_SPACES)
        .map(|index| PersistedSpace {
            id: SpaceId::from(index as u128 + 20_000),
            profile,
            name: "Space".into(),
            look: Default::default(),
        })
        .collect();
    *store.saved.lock().unwrap() = Some(zephium_core::session::SessionState {
        active_space: Some(spaces[0].id),
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        }],
        spaces,
        ..Default::default()
    });
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (mut shell, _, _, _) = setup_with_operation_log_and_failure(
        store,
        Box::new({
            let failures = failures.clone();
            move |failure| failures.lock().unwrap().push(failure)
        }),
    );
    shell.handle(Command::SelectStartupProfile("Work".into()));

    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert_eq!(shell.profiles.iter().count(), 1);
    assert!(!shell
        .profiles
        .iter()
        .any(|candidate| candidate.name == "Work"));
    assert_eq!(shell.blocker.profiles.len(), 1);
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
}

#[test]
fn startup_profile_fails_if_default_space_cannot_be_created_first() {
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (mut shell, _, _, _) = setup_with_operation_log_and_failure(
        Arc::new(FakeStore::default()),
        Box::new({
            let failures = failures.clone();
            move |failure| failures.lock().unwrap().push(failure)
        }),
    );
    let owner = ProfileId::from(10_000);
    for index in 0..zephium_core::session::MAX_SESSION_SPACES {
        assert!(shell.spaces.insert(Space {
            id: SpaceId::from(index as u128 + 30_000),
            profile: owner,
            name: "Full".into(),
            look: Default::default(),
        }));
    }
    shell.handle(Command::SelectStartupProfile("Work".into()));

    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert_eq!(shell.profiles.iter().count(), 0);
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
}

#[test]
fn startup_profile_selection_command_is_ignored_after_bootstrap() {
    let (mut shell, _, _) = setup();
    shell.handle(Command::Bootstrap);
    let focused_profile = shell.windows.focused().unwrap().profile;

    shell.handle(Command::SelectStartupProfile("Work".into()));

    assert_eq!(shell.windows.focused().unwrap().profile, focused_profile);
    assert_eq!(shell.startup_profile, None);
    assert_eq!(shell.profiles.iter().count(), 1);
}

#[test]
fn open_profile_by_name_before_bootstrap_becomes_startup_selection() {
    let (mut shell, _, _) = setup();

    let result = shell.operation_open_profile_by_name("Work");

    assert_eq!(result.outcome, OperationOutcome::Applied);
    assert_eq!(shell.startup_profile.as_deref(), Some("Work"));
}

#[test]
fn startup_profile_creation_failure_stops_instead_of_opening_a_fallback_profile() {
    let store = Arc::new(FakeStore::default());
    let profiles: Vec<_> = (0..zephium_core::session::MAX_SESSION_PROFILES)
        .map(|index| PersistedProfile {
            id: ProfileId::from(index as u128 + 1),
            name: format!("Profile {index}"),
            kind: if index == 0 {
                ProfileKind::Default
            } else {
                ProfileKind::Named
            },
        })
        .collect();
    let spaces: Vec<_> = profiles
        .iter()
        .enumerate()
        .map(|(index, profile)| PersistedSpace {
            id: SpaceId::from(index as u128 + 10_000),
            profile: profile.id,
            name: "Space".into(),
            look: Default::default(),
        })
        .collect();
    let state = zephium_core::session::SessionState {
        active_space: Some(spaces[0].id),
        profiles,
        spaces,
        ..Default::default()
    };
    *store.saved.lock().unwrap() = Some(state.clone());
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (mut shell, _, _, _) = setup_with_operation_log_and_failure(
        store.clone(),
        Box::new({
            let failures = failures.clone();
            move |failure| failures.lock().unwrap().push(failure)
        }),
    );

    shell.handle(Command::SelectStartupProfile("Overflow".into()));
    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
    assert_eq!(store.saved.lock().unwrap().as_ref(), Some(&state));

    shell.handle(Command::Bootstrap);
    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert_eq!(
        failures.lock().unwrap().as_slice(),
        &[ShellTerminalFailure::StartupProfileUnavailable]
    );
}

#[test]
fn default_startup_opens_a_new_tab_without_losing_or_loading_restored_pages() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let previous = active_id(&screen);
    navigate_and_commit(&mut shell, previous, "example.com");

    let (mut restarted, engine, screen) = setup_with(store.clone());
    restarted.handle(Command::Bootstrap);
    let fresh = active_id(&screen);
    assert_ne!(fresh, previous);
    let state = last(&screen);
    assert_eq!(state.tabs.len(), 2);
    assert!(state
        .tabs
        .iter()
        .any(|tab| tab.id == previous.to_string()
            && tab.url.as_deref() == Some("https://example.com/")));
    assert_eq!(restarted.items.tab(fresh).unwrap().url, None);
    assert!(engine
        .calls()
        .iter()
        .all(|call| !call.contains(&previous.to_string())));

    restarted.handle(Command::Bootstrap);
    assert_eq!(active_id(&screen), fresh);
    assert_eq!(last(&screen).tabs.len(), 2);
    restarted.persist();

    let (mut again, _, screen) = setup_with(store);
    again.handle(Command::Bootstrap);
    assert_eq!(again.items.tab(active_id(&screen)).unwrap().url, None);
    assert_eq!(last(&screen).tabs.len(), 2);
}

#[test]
fn new_tab_startup_restores_split_views_when_a_member_is_selected() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "example.com");
    shell.handle(Command::Open);
    let second = active_id(&screen);
    navigate_and_commit(&mut shell, second, "github.com");
    shell.handle(Command::SplitWith {
        other: first,
        axis: Axis::Row,
    });
    shell.persist();

    let (mut restarted, engine, screen) = setup_with(store);
    restarted.handle(Command::Bootstrap);
    assert_ne!(active_id(&screen), second);
    assert!(!restarted.items.tab(first).unwrap().has_view());
    assert!(!restarted.items.tab(second).unwrap().has_view());
    restarted.handle(Command::Activate(second));
    let panes = engine.last_layout();
    assert_eq!(panes.len(), 2);
    assert!(panes.contains(&first.to_string()) && panes.contains(&second.to_string()));
}

#[test]
fn new_tab_startup_at_the_item_limit_keeps_the_restored_active_tab() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let previous = active_id(&screen);
    navigate_and_commit(&mut shell, previous, "example.com");
    let space = shell.windows.focused().unwrap().space;
    for _ in 1..zephium_core::session::MAX_SESSION_ITEMS {
        assert!(shell.items.insert_unloaded_tab(
            ItemId::generate(),
            Placement::Space {
                space,
                section: SpaceSection::Today
            },
            url::Url::parse("https://example.com/").unwrap(),
            "Example",
        ));
    }
    shell.persist();

    let (mut restarted, _, screen) = setup_with(store);
    restarted.handle(Command::Bootstrap);
    assert_eq!(active_id(&screen), previous);
    assert_eq!(
        last(&screen).tabs.len(),
        zephium_core::session::MAX_SESSION_ITEMS
    );
    assert!(restarted.items.tab(previous).unwrap().has_view());
}

#[test]
fn restart_preserves_ids_actives_and_splits() {
    let store = Arc::new(FakeStore::default());
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.startup".into(), "continue".into());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "example.com");
    shell.handle(Command::Open);
    let second = active_id(&screen);
    navigate_and_commit(&mut shell, second, "github.com");
    shell.handle(Command::SplitWith {
        other: first,
        axis: Axis::Row,
    });

    let before = last(&screen);

    let (mut shell2, engine2, screen2) = setup_with(store);
    shell2.handle(Command::Bootstrap);
    let after = last(&screen2);

    // same ULIDs, same order, same active tab survive the restart
    let ids = |s: &ItemsState| s.tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&after), ids(&before));
    assert_eq!(after.active, before.active);
    // the split tree is restored and both panes get views again
    let panes = engine2.last_layout();
    assert_eq!(panes.len(), 2);
    assert!(panes.contains(&first.to_string()) && panes.contains(&second.to_string()));
}

#[test]
fn the_engine_learns_the_proxy_before_any_view_and_whenever_it_changes() {
    let store = Arc::new(FakeStore::default());
    store.settings.lock().unwrap().extend([
        ("network.proxy".to_owned(), "http".to_owned()),
        (
            "network.proxy-address".to_owned(),
            "proxy.example.com:3128".to_owned(),
        ),
    ]);
    let (mut shell, engine, _screen) = setup_with(store);
    shell.handle(Command::Bootstrap);
    assert_eq!(
        engine.proxies(),
        [Some(
            "--proxy-server=http://proxy.example.com:3128".to_owned()
        )]
    );

    shell.handle(Command::SetAppSetting {
        key: "network.proxy".into(),
        value: "socks5".into(),
    });
    shell.handle(Command::SetAppSetting {
        key: "network.proxy-address".into(),
        value: "".into(),
    });
    assert_eq!(
        engine.proxies(),
        [
            Some("--proxy-server=http://proxy.example.com:3128".to_owned()),
            Some("--proxy-server=socks5://proxy.example.com:3128".to_owned()),
            None,
        ]
    );
}

#[test]
fn anonymous_readers_learn_the_proxy_when_attached_and_whenever_it_changes() {
    let store = Arc::new(FakeStore::default());
    store.settings.lock().unwrap().extend([
        ("network.proxy".to_owned(), "http".to_owned()),
        (
            "network.proxy-address".to_owned(),
            "proxy.example.com:3128".to_owned(),
        ),
    ]);
    let (mut shell, _engine, _screen) = setup_with(store);
    let reported = Arc::new(Mutex::new(Vec::new()));
    let attach = |reported: &Arc<Mutex<Vec<Option<zephium_core::proxy::ProxyServer>>>>| {
        let sink = reported.clone();
        Command::AttachAppProxy(crate::AppProxyAttachment(Arc::new(move |server| {
            sink.lock().unwrap().push(server)
        })))
    };
    shell.handle(attach(&reported));
    let http = zephium_core::proxy::from_settings("http", "proxy.example.com:3128");
    assert_eq!(
        reported.lock().unwrap().as_slice(),
        std::slice::from_ref(&http)
    );
    shell.handle(Command::Bootstrap);
    assert_eq!(reported.lock().unwrap().len(), 1);

    let ignored = Arc::new(Mutex::new(Vec::new()));
    shell.handle(attach(&ignored));
    assert_eq!(reported.lock().unwrap().len(), 2);
    assert!(ignored.lock().unwrap().is_empty());

    for (key, value) in [
        ("network.proxy", "socks5"),
        ("network.proxy", "system"),
        ("network.proxy-address", ""),
    ] {
        shell.handle(Command::SetAppSetting {
            key: key.into(),
            value: value.into(),
        });
    }
    shell.handle(Command::SetAppSetting {
        key: "search.history".into(),
        value: "false".into(),
    });
    assert_eq!(
        reported.lock().unwrap().as_slice(),
        [
            http.clone(),
            http,
            zephium_core::proxy::from_settings("socks5", "proxy.example.com:3128"),
            None,
            None,
        ]
    );
}

#[test]
fn starting_with_pages_opens_the_list_in_front_and_loads_no_restored_tab() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "example.com");
    store.settings.lock().unwrap().extend([
        ("tabs.startup".to_owned(), "pages".to_owned()),
        (
            "tabs.startup-pages".to_owned(),
            "docs.example.org\nnot a page\nhttps://news.example.net/a".to_owned(),
        ),
    ]);

    let (mut shell2, engine2, screen2) = setup_with(store);
    shell2.handle(Command::Bootstrap);
    let after = last(&screen2);
    assert!(after.tabs.iter().any(|tab| tab.id == first.to_string()));
    assert_eq!(after.tabs.len(), 3);
    let front = active_id(&screen2);
    assert_ne!(front, first);
    let calls = engine2.calls();
    let created: Vec<_> = calls
        .iter()
        .filter(|call| call.starts_with("create "))
        .collect();
    assert_eq!(created.len(), 2, "{calls:?}");
    assert!(created[0].ends_with("https://docs.example.org/ [default]"));
    assert!(created[0].contains(&front.to_string()));
    assert!(created[1].ends_with("https://news.example.net/a [default]"));
    assert!(calls.iter().all(|call| !call.contains(&first.to_string())));
}

#[test]
fn an_empty_list_of_startup_pages_starts_where_the_person_left_off() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "example.com");
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.startup".to_owned(), "pages".to_owned());

    let (mut shell2, _engine2, screen2) = setup_with(store);
    shell2.handle(Command::Bootstrap);
    assert_eq!(active_id(&screen2), first);
}

#[test]
fn starting_with_a_new_tab_keeps_every_tab_and_loads_none_of_them() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "example.com");
    shell.handle(Command::Open);
    let second = active_id(&screen);
    navigate_and_commit(&mut shell, second, "github.com");
    shell.handle(Command::SplitWith {
        other: first,
        axis: Axis::Row,
    });
    shell.handle(Command::SetAppSetting {
        key: "tabs.startup".into(),
        value: "new-tab".into(),
    });
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.startup".into(), "new-tab".into());

    let (mut shell2, engine2, screen2) = setup_with(store);
    shell2.handle(Command::Bootstrap);
    let after = last(&screen2);
    let fresh = active_id(&screen2);
    assert!(![first, second].contains(&fresh));
    assert!(after.tabs.iter().any(|tab| tab.id == first.to_string()));
    assert!(after.tabs.iter().any(|tab| tab.id == second.to_string()));
    assert_eq!(
        after
            .tabs
            .iter()
            .find(|tab| tab.id == fresh.to_string())
            .unwrap()
            .url,
        None
    );
    assert!(engine2
        .calls()
        .iter()
        .all(|call| !call.contains(&first.to_string()) && !call.contains(&second.to_string())));
}

#[test]
fn qa_settings_tab_is_dropped_and_first_bootstrap_opens_a_usable_new_tab() {
    let profile = ProfileId::from(9200);
    let space = SpaceId::from(9201);
    let settings = ItemId::from(9202);
    let store = Arc::new(FakeStore {
        saved: Mutex::new(Some(SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Personal".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: space,
                profile,
                name: "Today".into(),
                look: Default::default(),
            }],
            items: vec![PersistedItem {
                id: settings,
                parent: None,
                placement: Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
                kind: PersistedKind::BrowserTab {
                    page: zephium_core::item::BrowserOwnedTab::Settings,
                },
            }],
            active_space: Some(space),
            active_item: Some(settings),
            splits: None,
            recently_closed: Vec::new(),
        })),
        ..Default::default()
    });
    let (mut shell, engine, screen) = setup_with(store);
    shell.handle(Command::Bootstrap);
    assert_ne!(active_id(&screen), settings);
    assert!(shell.items.tab(settings).is_none());
    assert_eq!(shell.active_browser_page(), None);
    assert_eq!(
        shell.browser_page_projected,
        Some((shell.windows.focused().unwrap().id, None)),
    );
    assert!(engine.last_layout().is_empty());
}

#[test]
fn bootstrap_never_creates_views_for_foreign_focus_or_split_references() {
    let local_profile = ProfileId::from(9100);
    let foreign_profile = ProfileId::from(9101);
    let local_space = SpaceId::from(9102);
    let sibling_space = SpaceId::from(9103);
    let foreign_space = SpaceId::from(9104);
    let local = ItemId::from(9105);
    let sibling = ItemId::from(9106);
    let foreign = ItemId::from(9107);
    let tab = |id, space, host: &str| PersistedItem {
        id,
        parent: None,
        placement: Placement::Space {
            space,
            section: SpaceSection::Today,
        },
        kind: PersistedKind::Tab {
            url: format!("https://{host}/"),
            title: host.into(),
            zoom: 1.0,
            last_active_ms: None,
        },
    };
    let store = Arc::new(FakeStore {
        saved: Mutex::new(Some(SessionState {
            profiles: vec![
                PersistedProfile {
                    id: local_profile,
                    name: "Local".into(),
                    kind: ProfileKind::Default,
                },
                PersistedProfile {
                    id: foreign_profile,
                    name: "Foreign".into(),
                    kind: ProfileKind::Named,
                },
            ],
            spaces: vec![
                PersistedSpace {
                    id: local_space,
                    profile: local_profile,
                    name: "Local".into(),
                    look: Default::default(),
                },
                PersistedSpace {
                    id: sibling_space,
                    profile: local_profile,
                    name: "Sibling".into(),
                    look: Default::default(),
                },
                PersistedSpace {
                    id: foreign_space,
                    profile: foreign_profile,
                    name: "Foreign".into(),
                    look: Default::default(),
                },
            ],
            items: vec![
                tab(local, local_space, "local.example"),
                tab(sibling, sibling_space, "sibling.example"),
                tab(foreign, foreign_space, "foreign.example"),
            ],
            active_space: Some(local_space),
            active_item: Some(foreign),
            splits: Some(Pane::Branch {
                axis: Axis::Row,
                ratio: 0.5,
                a: Box::new(Pane::Leaf(local)),
                b: Box::new(Pane::Leaf(sibling)),
            }),
            recently_closed: Vec::new(),
        })),
        ..Default::default()
    });

    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.startup".into(), "continue".into());
    let (mut shell, engine, screen) = setup_with(store);
    shell.handle(Command::Bootstrap);

    let win = shell.windows.focused().unwrap();
    assert_eq!(win.profile, local_profile);
    assert_eq!(win.space, local_space);
    assert_eq!(win.active, Some(local));
    assert!(win.splits.is_none());
    assert_eq!(active_id(&screen), local);
    assert_eq!(engine.last_layout(), vec![local.to_string()]);
    let calls = engine.calls();
    assert!(calls
        .iter()
        .any(|call| call.starts_with(&format!("create {local} "))));
    assert!(!calls
        .iter()
        .any(|call| call.starts_with(&format!("create {sibling} "))));
    assert!(!calls
        .iter()
        .any(|call| call.starts_with(&format!("create {foreign} "))));
}

#[test]
fn restart_discards_oversized_split_before_creating_views() {
    let store = Arc::new(FakeStore::default());
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.startup".into(), "continue".into());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let mut ids = vec![active_id(&screen)];
    navigate_and_commit(&mut shell, ids[0], "pane0.example");
    for n in 1..=MAX_VISIBLE_PANES {
        shell.handle(Command::Open);
        let id = active_id(&screen);
        navigate_and_commit(&mut shell, id, &format!("pane{n}.example"));
        ids.push(id);
    }

    let mut state = store.saved.lock().unwrap().clone().unwrap();
    state.active_item = Some(ids[0]);
    state.splits = Some(
        ids[1..]
            .iter()
            .fold(Pane::Leaf(ids[0]), |tree, id| Pane::Branch {
                axis: Axis::Row,
                ratio: 0.5,
                a: Box::new(tree),
                b: Box::new(Pane::Leaf(*id)),
            }),
    );
    *store.saved.lock().unwrap() = Some(state);

    let (mut restored, engine, _screen) = setup_with(store);
    restored.handle(Command::Bootstrap);
    assert_eq!(engine.last_layout(), vec![ids[0].to_string()]);
    assert!(restored.windows.focused().unwrap().splits.is_none());
    assert_eq!(
        engine
            .calls()
            .iter()
            .filter(|call| call.starts_with("create "))
            .count(),
        1,
        "oversized restored panes must not trigger a controller storm"
    );
}

#[test]
fn bootstrap_uses_the_latest_sidebar_geometry_published_before_window_creation() {
    let (mut shell, _engine, _screen) = setup();
    shell.handle(Command::SetSidebarHidden(true));
    shell.handle(Command::SetSidebarHidden(false));
    shell.handle(Command::SetSidebarHidden(true));
    shell.handle(Command::SetSidebarWidth(310.0, false));
    shell.handle(Command::SetSidebarWidth(330.0, false));
    shell.handle(Command::Bootstrap);

    let metrics = shell.windows.focused().unwrap().metrics;
    assert!(metrics.sidebar_hidden);
    assert_eq!(metrics.sidebar_width, 330.0);
}

#[test]
fn bootstrap_is_idempotent_across_chrome_reloads() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    shell.handle(Command::Navigate {
        id: first,
        input: "example.com".into(),
    });

    shell.handle(Command::SetSidebarHidden(true));
    shell.handle(Command::PeekSidebar {
        peek: true,
        slide: false,
    });
    let window = shell.windows.focused().unwrap().id;
    // chrome webview reloaded (dev HMR): same window, same stage, state kept
    shell.handle(Command::Bootstrap);
    assert_eq!(
        engine
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("raise@"))
            .collect::<Vec<_>>(),
        [
            format!("raise@{window} false"),
            format!("raise@{window} true"),
            format!("raise@{window} false")
        ]
    );
    assert_eq!(active_id(&screen), first);
    let windows: std::collections::HashSet<String> = engine
        .calls()
        .iter()
        .filter_map(|c| c.split(' ').next().map(String::from))
        .filter(|c| c.starts_with("layout@"))
        .collect();
    assert_eq!(windows.len(), 1, "one window, one stage: {windows:?}");
    assert_eq!(last(&screen).tabs.len(), 1);
}

#[test]
fn exhausted_space_aggregate_refuses_first_run_without_panicking() {
    let (mut shell, _engine, _screen) = setup();
    let profile = ProfileId::from(26_200);
    assert!(shell.profiles.insert(Profile {
        id: profile,
        name: "Personal".into(),
        kind: ProfileKind::Default,
    }));
    for index in 0..zephium_core::session::MAX_SESSION_SPACES {
        assert!(shell.spaces.insert(Space {
            id: SpaceId::from(27_000 + index as u128),
            profile,
            name: "Full".into(),
            look: Default::default(),
        }));
    }

    assert!(shell.create_default_space().is_none());
}

#[test]
fn failed_pending_profile_deletion_load_prevents_bootstrap_views_and_native_erasure() {
    let store = Arc::new(FakeStore::default());
    store
        .pending_load_failures
        .store(1, std::sync::atomic::Ordering::Release);
    let (mut shell, engine, screen) = setup_with(store);

    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert!(last(&screen).tabs.is_empty());
    let calls = engine.calls();
    assert!(!calls.iter().any(|call| call.starts_with("create ")));
    assert!(!calls.iter().any(|call| call.starts_with("erase-profile ")));
}

#[test]
fn failed_session_load_never_bootstraps_or_overwrites_storage() {
    let store = Arc::new(FakeStore::default());
    *store.load_failed.lock().unwrap() = true;
    let (mut shell, engine, screen) = setup_with(store.clone());

    shell.handle(Command::Bootstrap);
    shell.persist();

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert!(last(&screen).tabs.is_empty());
    assert!(!store.events.lock().unwrap().contains(&"save"));
    assert!(engine.calls().is_empty());
}

#[test]
fn an_unrestorable_session_is_set_aside_and_the_browser_opens_with_its_profile() {
    let store = Arc::new(FakeStore::default());
    *store.recovery_reason.lock().unwrap() = Some("corrupt authoritative session snapshot".into());
    let profile = ProfileId::from(32_000);
    *store.set_aside.lock().unwrap() = Some(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        }],
        ..SessionState::default()
    });
    let (mut shell, _engine, _screen) = setup_with(store);

    shell.handle(Command::Bootstrap);

    assert!(shell.bootstrapped);
    assert!(shell.session_set_aside);
    assert_eq!(shell.windows.focused().unwrap().profile, profile);
}

#[test]
fn recovery_required_never_bootstraps_or_overwrites_storage_when_it_cannot_be_set_aside() {
    let store = Arc::new(FakeStore::default());
    *store.recovery_reason.lock().unwrap() = Some("snapshot is not canonical".into());
    let (mut shell, engine, screen) = setup_with(store.clone());

    shell.handle(Command::Bootstrap);
    shell.persist();

    assert!(!shell.bootstrapped);
    assert!(shell.windows.focused().is_none());
    assert!(last(&screen).tabs.is_empty());
    assert!(!store.events.lock().unwrap().contains(&"save"));
    assert!(engine.calls().is_empty());
}

#[test]
fn degraded_ancillary_profiles_are_recorded_without_blocking_exact_session_bootstrap() {
    let store = Arc::new(FakeStore::default());
    let profile = ProfileId::from(31_000);
    let space = SpaceId::from(31_001);
    *store.saved.lock().unwrap() = Some(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            id: space,
            profile,
            name: "Space".into(),
            look: Default::default(),
        }],
        active_space: Some(space),
        ..SessionState::default()
    });
    store.degraded_profiles.lock().unwrap().push(profile);
    let (mut shell, _engine, _screen) = setup_with(store);

    shell.handle(Command::Bootstrap);

    assert!(shell.bootstrapped);
    assert_eq!(
        shell.degraded_storage_profiles,
        std::collections::HashSet::from([profile])
    );
    assert!(shell.profiles.get(profile).is_some());
}

#[test]
fn forged_degraded_profile_report_cannot_bootstrap_an_unrelated_session() {
    let store = Arc::new(FakeStore::default());
    let profile = ProfileId::from(32_000);
    let space = SpaceId::from(32_001);
    *store.saved.lock().unwrap() = Some(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            id: space,
            profile,
            name: "Space".into(),
            look: Default::default(),
        }],
        active_space: Some(space),
        ..SessionState::default()
    });
    store
        .degraded_profiles
        .lock()
        .unwrap()
        .push(ProfileId::from(99_999));
    let (mut shell, engine, _screen) = setup_with(store);

    shell.handle(Command::Bootstrap);

    assert!(!shell.bootstrapped);
    assert!(shell.degraded_storage_profiles.is_empty());
    assert!(engine.calls().is_empty());
}

#[test]
fn persisted_new_tab_destination_is_loaded_at_startup_and_invalid_values_stay_blank() {
    for destination in [
        "https://start.example/",
        "file:///etc/hosts",
        "not an address",
    ] {
        let store = Arc::new(FakeStore::default());
        store
            .settings
            .lock()
            .unwrap()
            .insert("tabs.new-page".into(), destination.into());
        let (mut shell, engine, screen) = setup_with(store);
        shell.handle(Command::Bootstrap);
        let id = active_id(&screen);
        if destination.starts_with("https:") {
            assert!(engine
                .calls()
                .iter()
                .any(|call| call == &format!("create {id} {destination} [default]")));
        } else {
            assert!(shell.is_untouched_new_tab(id));
            assert!(engine
                .calls()
                .iter()
                .all(|call| !call.contains(destination)));
        }
    }
}

#[test]
fn startup_reuses_the_restored_active_tab_at_the_destination() {
    let destination = "https://start.example/";
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, destination);
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.new-page".into(), destination.into());

    for _ in 0..2 {
        let (mut restarted, engine, screen) = setup_with(store.clone());
        restarted.handle(Command::Bootstrap);
        assert_eq!(active_id(&screen), first);
        assert_eq!(last(&screen).tabs.len(), 1);
        assert!(restarted.is_new_tab_stand_in(first));
        assert!(engine
            .calls()
            .contains(&format!("create {first} {destination} [default]")));
        restarted.persist();
    }
}

#[test]
fn startup_reuses_the_restored_destination_after_a_www_redirect() {
    let destination = "https://start.example/";
    let redirected = "https://www.start.example/";
    let store = Arc::new(FakeStore::default());
    store.settings.lock().unwrap().extend([
        ("tabs.startup".to_owned(), "new-tab".to_owned()),
        ("tabs.new-page".to_owned(), destination.to_owned()),
    ]);
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    commit_url(&mut shell, first, redirected);
    shell.persist();
    drop(shell);

    for _ in 0..2 {
        let (mut restarted, engine, screen) = setup_with(store.clone());
        restarted.handle(Command::Bootstrap);
        assert_eq!(active_id(&screen), first);
        assert_eq!(last(&screen).tabs.len(), 1);
        let before = engine.calls();
        assert!(before.contains(&format!("create {first} {redirected} [default]")));

        let closed = restarted.handle_operation(Command::Close(first));
        assert_eq!(closed.outcome, OperationOutcome::NoOp);
        assert_eq!(active_id(&screen), first);
        assert_eq!(engine.calls(), before);
        restarted.persist();
    }
}

#[test]
fn closing_the_lone_restored_destination_tab_is_a_no_op() {
    let destination = "https://start.example/";
    let store = Arc::new(FakeStore::default());
    store.settings.lock().unwrap().extend([
        ("tabs.startup".to_owned(), "continue".to_owned()),
        ("tabs.new-page".to_owned(), destination.to_owned()),
    ]);
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let first = active_id(&screen);
    commit_url(&mut shell, first, destination);
    shell.persist();
    drop(shell);

    let (mut restarted, engine, screen) = setup_with(store);
    restarted.handle(Command::Bootstrap);
    assert_eq!(active_id(&screen), first);
    assert_eq!(last(&screen).tabs.len(), 1);
    let before = engine.calls();

    let closed = restarted.handle_operation(Command::Close(first));

    assert_eq!(closed.outcome, OperationOutcome::NoOp);
    assert_eq!(active_id(&screen), first);
    assert_eq!(engine.calls(), before);
    assert!(restarted.recently_closed.is_empty());
}

#[test]
fn startup_opens_the_destination_when_the_restored_active_tab_is_elsewhere() {
    let destination = "https://start.example/";
    let elsewhere = "https://elsewhere.example/";
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let previous = active_id(&screen);
    navigate_and_commit(&mut shell, previous, elsewhere);
    store
        .settings
        .lock()
        .unwrap()
        .insert("tabs.new-page".into(), destination.into());

    let (mut restarted, engine, screen) = setup_with(store);
    restarted.handle(Command::Bootstrap);

    let fresh = active_id(&screen);
    assert_ne!(fresh, previous);
    let state = last(&screen);
    assert_eq!(state.tabs.len(), 2);
    assert!(state
        .tabs
        .iter()
        .any(|tab| tab.id == previous.to_string() && tab.url.as_deref() == Some(elsewhere)));
    assert!(engine
        .calls()
        .contains(&format!("create {fresh} {destination} [default]")));
}
