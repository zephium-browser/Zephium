//! Which search pages share a store. Never keep a controller alive for a check.

use std::sync::{atomic::Ordering, Arc, Mutex};
use webview2_com::GetCookiesCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2CookieList, ICoreWebView2_13, ICoreWebView2_2,
};
use windows_core::{w, Interface as _, BOOL, PWSTR};
use wry::WebViewExtWindows as _;
use zephium_core::{ids::ItemId, ports::engine::Partition};

use crate::platform::imp::{take_pwstr_bounded, BrowserProcessGeneration};

#[derive(Clone, Copy)]
pub enum Page {
    Main,
    Visible,
    Answered,
    Wall,
}

#[derive(Clone)]
struct Store {
    partition: Partition,
    name: String,
    private: bool,
    browser: BrowserProcessGeneration,
}

impl Store {
    fn same(&self, other: &Self) -> bool {
        self.partition == other.partition
            && self.name == other.name
            && self.private == other.private
            && (!self.private || self.browser == other.browser)
    }
}

#[derive(Clone, Default)]
pub struct Stores(Arc<Mutex<Seen>>);

#[derive(Default)]
struct Seen {
    main: Option<Store>,
    visible: Option<Store>,
}

fn yes(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    }
}

fn answer(cookies: ICoreWebView2CookieList) -> Option<bool> {
    let mut count = 0;
    // SAFETY: the callback owns the list and each index is in range.
    unsafe { cookies.Count(&mut count) }.ok()?;
    for index in 0..count.min(256) {
        // SAFETY: the name is an owned out-string, released below.
        let cookie = unsafe { cookies.GetValueAtIndex(index) }.ok()?;
        let mut raw = PWSTR::null();
        let read = unsafe { cookie.Name(&mut raw) };
        let name = take_pwstr_bounded(raw, 4096, 4096)?;
        read.ok()?;
        if name == "SOCS" {
            return Some(true);
        }
    }
    (count <= 256).then_some(false)
}

impl Stores {
    pub fn check(
        &self,
        engine: &crate::WebviewEngine,
        id: ItemId,
        page: Page,
        done: impl Fn() + Send + 'static,
    ) {
        let stores = self.clone();
        let label = match page {
            Page::Main => "main",
            Page::Visible => "visible",
            Page::Answered => "answered",
            Page::Wall => "wall",
        };
        let dispatch = engine.run_for_active_item_with_token(id, move |host, token| {
            let check = || {
                let view = host
                    .views
                    .get(&id)
                    .filter(|v| v.event_permit.matches_token(&token))?;
                let partition = *host.partitions.get(&id)?;
                let observer = host
                    .browser_process_exit_observers
                    .get(&partition.profile())?;
                let core = view.webview();
                let source = core.cast::<ICoreWebView2_2>().ok()?;
                // SAFETY: all getters run on the live controller's apartment.
                let environment = unsafe { source.Environment() }.ok()?;
                if !observer.matches_environment(&environment) {
                    return None;
                }
                let profile = unsafe { core.cast::<ICoreWebView2_13>().ok()?.Profile() }.ok()?;
                let mut private = BOOL::default();
                let mut raw = PWSTR::null();
                // SAFETY: initialized outputs, with the name released here.
                unsafe { profile.IsInPrivateModeEnabled(&mut private) }.ok()?;
                let read = unsafe { profile.ProfileName(&mut raw) };
                let name = take_pwstr_bounded(raw, 128, 512)?;
                read.ok()?;
                let store = Store {
                    partition,
                    name,
                    private: private.as_bool(),
                    browser: observer.generation(),
                };
                let kind = match (partition, store.private) {
                    (_, true) => "in-private",
                    (Partition::Ephemeral(_), false) => "temporary",
                    _ => "persistent",
                };
                let mut seen = stores.0.lock().ok()?;
                match page {
                    Page::Main => seen.main = Some(store.clone()),
                    Page::Visible | Page::Answered => seen.visible = Some(store.clone()),
                    Page::Wall => {}
                }
                let same = yes(seen.main.as_ref().map(|main| store.same(main)));
                let visible = yes(seen.visible.as_ref().map(|open| store.same(open)));
                drop(seen);
                let alone = host
                    .partitions
                    .iter()
                    .all(|(other, owner)| *other == id || *owner != partition);
                let handler = GetCookiesCompletedHandler::create(Box::new(move |result, cookies| {
                    if token.load(Ordering::Acquire) {
                        let held = yes(result.ok().and(cookies).and_then(answer));
                        eprintln!(
                            "SEEN wall step=store source={label} profile={kind} same={same} same_visible={visible} answer={held} alone={alone}"
                        );
                    }
                    done();
                    Ok(())
                }));
                // SAFETY: the manager retains the handler. Ask only for the results page.
                let manager = unsafe { source.CookieManager() }.ok()?;
                unsafe { manager.GetCookies(w!("https://www.google.com/search"), &handler) }.ok()
            };
            if check().is_none() {
                eprintln!("SEEN wall step=store source={label} error=unavailable");
            }
        });
        if dispatch != zephium_core::ports::engine::NativeDispatch::Scheduled {
            eprintln!("SEEN wall step=store source={label} error=dispatch");
        }
    }
}

#[test]
fn a_new_browser_loses_only_the_private_store() {
    use zephium_core::ids::ProfileId;
    let id = ProfileId::generate();
    let mut store = Store {
        partition: Partition::Ephemeral(id),
        name: String::new(),
        private: true,
        browser: BrowserProcessGeneration::for_test(1),
    };
    let mut later = store.clone();
    later.browser = BrowserProcessGeneration::for_test(2);
    assert!(!store.same(&later));
    store.private = false;
    later.private = false;
    assert!(store.same(&later));
    later.partition = Partition::Ephemeral(ProfileId::generate());
    assert!(!store.same(&later));
}
