use super::*;
use crate::{BrowserPage, SpaceCommand};
use zephium_core::item::{BrowserOwnedTab, TabContent};

fn enable_settings_tab(shell: &mut Shell) {
    shell.handle(Command::SetAppSetting {
        key: "tabs.settings-tab".into(),
        value: "true".into(),
    });
}

fn open_settings(shell: &mut Shell) {
    shell.handle(Command::ShowBrowserPage(Some(BrowserPage::Settings)));
}

#[test]
fn settings_reuses_its_tab_in_each_space_and_leaves_the_web_page_untouched() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let home = shell.windows.focused().unwrap().space;
    let web = active_id(&screen);
    navigate_and_commit(&mut shell, web, "settings-return.example");
    enable_settings_tab(&mut shell);
    open_settings(&mut shell);
    let settings = active_id(&screen);
    assert_ne!(settings, web);
    let tab = shell.items.tab(settings).unwrap();
    assert_eq!(
        tab.content,
        TabContent::BrowserOwned(BrowserOwnedTab::Settings)
    );
    assert!(tab.url.is_none() && !tab.has_view());
    assert!(engine.last_layout().is_empty());

    shell.handle(Command::ShowBrowserPage(None));
    assert_eq!(active_id(&screen), web);
    assert_eq!(engine.last_layout(), vec![web.to_string()]);
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), settings);
    shell.handle(Command::Activate(web));
    shell.handle(Command::Space(Box::new(SpaceCommand::Create {
        name: "Other".into(),
        look: Default::default(),
    })));
    open_settings(&mut shell);
    let other = active_id(&screen);
    assert_ne!(other, settings);
    assert_eq!(shell.items.settings_tab_ids().len(), 2);

    shell.handle(Command::Run("tab.close".into()));
    assert!(shell.items.tab(other).is_none());
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(home))));
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), settings);
    assert_eq!(shell.items.settings_tab_ids(), vec![settings]);
}

#[test]
fn closing_settings_waits_for_chrome_and_can_be_retried_after_refusal() {
    let (mut shell, _engine, chrome, screen) = setup_with_async_chrome();
    shell.handle(Command::Bootstrap);
    let web = active_id(&screen);
    enable_settings_tab(&mut shell);
    open_settings(&mut shell);
    let settings = active_id(&screen);
    assert_ne!(settings, web);
    shell.handle(Command::SetAppSetting {
        key: "tabs.settings-tab".into(),
        value: "false".into(),
    });
    open_settings(&mut shell);
    for applied in [false, true] {
        shell.handle(Command::Run("tab.close".into()));
        let (revision, _) = chrome.complete_browser_return(applied);
        assert_eq!(active_id(&screen), settings);
        shell.browser_chrome_restored(revision, applied);
        assert_eq!(shell.items.tab(settings).is_some(), !applied);
    }
    assert_eq!(active_id(&screen), web);
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), web);
    assert_eq!(shell.active_browser_page(), Some(BrowserPage::Settings));
}

#[test]
fn a_rejected_preference_does_not_change_how_settings_opens() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    let web = active_id(&screen);
    store
        .reject_settings
        .store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(
        shell
            .operation_set_app_setting("tabs.settings-tab".into(), "true".into())
            .outcome,
        OperationOutcome::Rejected
    );
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), web);
    assert_eq!(shell.active_browser_page(), Some(BrowserPage::Settings));
    assert!(shell.items.settings_tab_ids().is_empty());
}

#[test]
fn settings_from_work_or_a_private_window_stays_a_window_page() {
    let (mut shell, _engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    enable_settings_tab(&mut shell);
    let web = active_id(&screen);
    shell.handle(Command::ShowBrowserPage(Some(BrowserPage::Work)));
    assert_eq!(shell.active_browser_page(), Some(BrowserPage::Work));
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), web);
    assert_eq!(shell.active_browser_page(), Some(BrowserPage::Settings));
    shell.handle(Command::ShowBrowserPage(None));

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = active_id(&screen);
    assert_ne!(private, web);
    open_settings(&mut shell);
    assert_eq!(active_id(&screen), private);
    assert_eq!(shell.active_browser_page(), Some(BrowserPage::Settings));
    assert!(shell.items.settings_tab_ids().is_empty());
}

#[test]
fn an_unread_preference_cannot_erase_a_saved_settings_tab() {
    let store = Arc::new(FakeStore::default());
    let (mut shell, _engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    enable_settings_tab(&mut shell);
    open_settings(&mut shell);
    let settings = active_id(&screen);
    shell.persist();
    drop(shell);

    *store.unavailable_setting.lock().unwrap() = Some("tabs.settings-tab");
    let (mut restored, _engine, screen) = setup_with(store.clone());
    restored.handle(Command::Bootstrap);
    assert_eq!(restored.items.settings_tab_ids(), vec![settings]);
    assert_ne!(active_id(&screen), settings);
    restored.persist();
    drop(restored);

    *store.unavailable_setting.lock().unwrap() = None;
    let (mut recovered, _engine, screen) = setup_with(store);
    recovered.handle(Command::Bootstrap);
    open_settings(&mut recovered);
    assert_eq!(active_id(&screen), settings);
}

#[test]
fn startup_can_restore_settings_or_leave_it_behind_a_new_tab() {
    for startup in ["continue", "new-tab"] {
        let store = Arc::new(FakeStore::default());
        let (mut shell, _engine, screen) = setup_with(store.clone());
        shell.handle(Command::Bootstrap);
        enable_settings_tab(&mut shell);
        open_settings(&mut shell);
        let settings = active_id(&screen);
        shell.persist();
        drop(shell);

        store
            .settings
            .lock()
            .unwrap()
            .insert("tabs.startup".into(), startup.into());
        let (mut restored, _engine, screen) = setup_with(store);
        restored.handle(Command::Bootstrap);
        assert_eq!(restored.items.settings_tab_ids(), vec![settings]);
        if startup == "new-tab" {
            let active = active_id(&screen);
            assert_ne!(active, settings);
            let fresh = restored.items.tab(active).unwrap();
            assert!(fresh.url.is_none() && fresh.content == TabContent::Web);
        } else {
            assert_eq!(active_id(&screen), settings);
            assert_eq!(restored.active_browser_page(), Some(BrowserPage::Settings));
        }
        open_settings(&mut restored);
        assert_eq!(active_id(&screen), settings);
        assert_eq!(restored.items.settings_tab_ids(), vec![settings]);
    }
}
