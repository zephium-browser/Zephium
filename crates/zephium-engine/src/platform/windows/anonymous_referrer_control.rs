//! A real page walks two loopback sites that ask for its address in every way
//! they can, first as an ordinary page and then behind the fence agent pages
//! get. The macOS test beside `tests/anonymous_site` asks for the same.
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

use std::{
    cell::Cell,
    collections::BTreeSet,
    rc::Rc,
    time::{Duration, Instant},
};

use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows as _, WebViewExtWindows as _};

use super::super::{
    attest_environment, browser_process_for_environment, install_browser_process_exit_observer,
    pump_browser_exit_callbacks, wait_for_browser_process_exit,
};
use super::ProbeHostWindow;
use site::{leaks, leave, listen, required, silent, Log, CHROMIUM, MEDIA, PARTS, REFUSED, WALK};

#[path = "../../../tests/anonymous_site/mod.rs"]
mod site;

const TIMEOUT: Duration = Duration::from_secs(30);
/// How long to look for parts that may never be asked for.
const OPTIONAL: Duration = Duration::from_secs(5);

#[test]
fn anonymous_pages_never_send_an_address_or_refuse() {
    let ordinary = Log::default();
    walk(&ordinary, None);
    assert_eq!(
        silent(&ordinary),
        Vec::<String>::new(),
        "missing positive control"
    );
    let seen: BTreeSet<String> = ordinary
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.path.clone())
        .collect();

    let anonymous = Log::default();
    walk(&anonymous, Some(&seen));
    assert_eq!(leaks(&anonymous), Vec::<String>::new());
    // Its later renewals go around the fence, so it may not even start.
    let anonymous = anonymous.lock().unwrap();
    let service = anonymous.iter().find(|r| r.path.ends_with("/service"));
    assert!(service.is_none(), "a service worker was requested");
}

/// Walks one page through three policies on two sites. `anonymous` holds what
/// the ordinary page asked for.
fn walk(log: &Log, anonymous: Option<&BTreeSet<String>>) {
    let ports = listen(log);
    let directory = tempfile::Builder::new()
        .prefix("zephium-anonymous-referrer-")
        .tempdir()
        .unwrap();
    let path = directory.path().to_owned();
    // A failure leaves the folder for as long as a process may use it.
    let path_kept = directory.keep();
    let host = ProbeHostWindow::new().ok().expect("a window");
    let mut context = WebContext::new(Some(path.clone()));
    let opened = Rc::new(Cell::new(false));
    let open = opened.clone();
    let mut view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url("about:blank")
        .with_incognito(true)
        .with_visible(false)
        .with_additional_browser_args(crate::network::browser_arguments())
        .with_navigation_event_handler(move |event| {
            if event.phase == wry::NavigationEventPhase::Finished {
                open.set(true);
            }
        })
        .build_as_child(&host)
        .unwrap();
    let environment = view.environment();
    let process = browser_process_for_environment(&environment).unwrap();
    let observer =
        install_browser_process_exit_observer(&environment, process.id(), |_| {}).unwrap();
    attest_environment(&environment, &path).unwrap();
    let mut policy = anonymous.map(|_| {
        super::super::work_network::WorkNetworkPolicy::install(
            &view,
            crate::platform::work_document_navigation::WorkDocumentNavigation::default(),
            true,
        )
        .unwrap()
    });
    wait("the blank page", || opened.get());
    view.load_url(&format!("http://127.0.0.1:{}/start", ports[0]))
        .unwrap();

    let requested = |path: &str| log.lock().unwrap().iter().any(|r| r.path == path);
    for (policy, next) in WALK {
        let mut wanted = required(policy, PARTS);
        wanted.extend(required(policy, CHROMIUM));
        let mut optional = required(policy, MEDIA);
        if anonymous.is_some() {
            optional.extend(required(policy, &["ping", "shared"]));
            // An agent's page posts a document only once that is approved.
            let posts = required(policy, &["form"]);
            wanted.retain(|path| !posts.contains(path));
        } else {
            wanted.extend(required(policy, REFUSED));
        }
        let deadline = Instant::now() + TIMEOUT;
        while !wanted.is_empty() {
            assert!(
                Instant::now() < deadline,
                "no sign of the {policy} page's parts, anonymous {}: {wanted:?}",
                anonymous.is_some()
            );
            pump_browser_exit_callbacks(deadline);
            wanted.retain(|path| !requested(path));
        }
        if let Some(seen) = anonymous {
            optional.retain(|path| seen.contains(path));
        }
        let deadline = Instant::now() + OPTIONAL;
        while Instant::now() < deadline && !optional.iter().all(|path| requested(path)) {
            pump_browser_exit_callbacks(deadline);
        }
        let next = match anonymous {
            Some(_) => next.replace("form:", "a:"),
            None => next.into(),
        };
        view.evaluate_script(&leave(&next)).unwrap();
    }
    let arrivals = || {
        let log = log.lock().unwrap();
        log.iter().filter(|r| r.path == "/arrived").count()
    };
    wait("the last page", || arrivals() == 1);
    view.evaluate_script("location.reload()").unwrap();
    wait("the last page again", || arrivals() == 2);

    assert!(policy.as_mut().is_none_or(|policy| policy.retire()));
    drop(policy);
    assert!(view.close().is_ok());
    drop(view);
    drop(context);
    drop(environment);
    let exited =
        wait_for_browser_process_exit(&process, &observer.proof(), Instant::now() + TIMEOUT);
    drop(observer);
    drop(process);
    drop(host);
    assert!(exited, "the browser did not end");
    std::fs::remove_dir_all(path_kept).unwrap();
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done() {
        assert!(Instant::now() < deadline, "no sign of {what}");
        pump_browser_exit_callbacks(deadline);
    }
}
