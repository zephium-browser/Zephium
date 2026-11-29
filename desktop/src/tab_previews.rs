use tauri::Manager;
use zephium_app::home::{HomeCommand, PictureKey, Reply};
use zephium_core::home::{HomeNode, SearchId};
use zephium_core::ids::{ItemId, ProfileId, WindowId};

pub(crate) const SCHEME: &str = "zephium-preview";
/// Longest path either kind of picture is asked for at.
const MAX_PATH_BYTES: usize = 128;
const MAX_QUERY_BYTES: usize = 22;
const HOME_PREFIX: &str = "/home/";

#[cfg(target_os = "windows")]
const ORIGIN: &str = "http://zephium-preview.localhost";
#[cfg(not(target_os = "windows"))]
const ORIGIN: &str = "zephium-preview://localhost";

/// Where the main frame reads a picture Home named.
pub(crate) fn home_picture_url(key: &PictureKey) -> String {
    format!(
        "{ORIGIN}{HOME_PREFIX}{}/{}/{}?v={}",
        key.profile, key.search, key.node, key.revision
    )
}

pub(crate) fn reading_url(search: &str, id: &str, index: u16) -> String {
    format!("{ORIGIN}/reading/{search}/{id}/{index}")
}
fn reading_key(path: &str) -> Option<(&str, &str, u16)> {
    if path.len() > MAX_PATH_BYTES {
        return None;
    }
    let mut fields = path.strip_prefix("/reading/")?.split('/');
    let (search, id, index) = (fields.next()?, fields.next()?, fields.next()?);
    let n = index.parse::<u16>().ok()?;
    (fields.next().is_none()
        && super::home::search_id(search).is_some()
        && super::home::entry_id(id)
        && n < 12
        && n.to_string() == index)
        .then_some((search, id, n))
}

fn revision(query: Option<&str>) -> Option<u64> {
    let version = query
        .filter(|value| value.len() <= MAX_QUERY_BYTES)?
        .strip_prefix("v=")?;
    let revision = version.parse::<u64>().ok()?;
    (revision.to_string() == version).then_some(revision)
}

/// A Home picture, asked for by the main frame only, in exactly the form
/// [`home_picture_url`] writes.
fn home_key(
    label: &str,
    method: &tauri::http::Method,
    path: &str,
    query: Option<&str>,
) -> Option<PictureKey> {
    if label != super::MAIN_LABEL
        || *method != tauri::http::Method::GET
        || path.len() > MAX_PATH_BYTES
    {
        return None;
    }
    let mut parts = path.strip_prefix(HOME_PREFIX)?.split('/');
    let (profile, search, node) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let key = PictureKey {
        profile: ProfileId::parse(profile)?,
        search: SearchId::parse(search)?,
        node: HomeNode::parse(node)?,
        revision: revision(query)?,
    };
    (key.profile.to_string() == profile).then_some(key)
}

fn request_key(
    label: &str,
    method: &tauri::http::Method,
    path: &str,
    query: Option<&str>,
) -> Option<(WindowId, ItemId, u64)> {
    if *method != tauri::http::Method::GET || path.len() > MAX_PATH_BYTES {
        return None;
    }
    let path = if label == super::MAIN_LABEL {
        path.strip_prefix("/restore")?
    } else if label == super::overlay::PANEL_LABEL {
        path
    } else {
        return None;
    };
    let (window, tab) = path.strip_prefix('/')?.split_once('/')?;
    let window_id = window.parse::<WindowId>().ok()?;
    let tab_id = ItemId::parse(tab)?;
    let revision = revision(query)?;
    (window_id.to_string() == window && tab_id.to_string() == tab)
        .then_some((window_id, tab_id, revision))
}

fn response(bytes: Option<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(if bytes.is_some() { 200 } else { 404 })
        .header("Content-Type", "image/jpeg")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "default-src 'none'; sandbox")
        .body(bytes.unwrap_or_default())
        .unwrap_or_default()
}

pub(crate) fn serve(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    if request.uri().path().starts_with("/reading/") {
        if context.webview_label() != super::MAIN_LABEL
            || *request.method() != tauri::http::Method::GET
            || request.uri().query().is_some()
        {
            responder.respond(response(None));
            return;
        }
        let Some((search, id, index)) = reading_key(request.uri().path()) else {
            responder.respond(response(None));
            return;
        };
        let (search, id) = (search.to_owned(), id.to_owned());
        let app = context.app_handle().clone();
        tauri::async_runtime::spawn(async move {
            responder.respond(response(
                super::home::reading::image(&app, &search, &id, index).await,
            ));
        });
        return;
    }
    if let Some(key) = home_key(
        context.webview_label(),
        request.method(),
        request.uri().path(),
        request.uri().query(),
    ) {
        serve_home(&context, key, responder);
        return;
    }
    let Some((window, tab, revision)) = request_key(
        context.webview_label(),
        request.method(),
        request.uri().path(),
        request.uri().query(),
    ) else {
        responder.respond(response(None));
        return;
    };
    let Some(shell) = context.app_handle().try_state::<zephium_app::Handle>() else {
        responder.respond(response(None));
        return;
    };
    let (done, reply) = std::sync::mpsc::sync_channel(1);
    if !shell.dispatch(zephium_app::Command::ReadTabPreview {
        restoring: context.webview_label() == super::MAIN_LABEL,
        window,
        tab,
        revision,
        done,
    }) {
        responder.respond(response(None));
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        responder.respond(response(
            reply
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok()
                .flatten(),
        ));
    });
}

fn serve_home(
    context: &tauri::UriSchemeContext<'_, tauri::Wry>,
    key: PictureKey,
    responder: tauri::UriSchemeResponder,
) {
    let Some(shell) = context.app_handle().try_state::<zephium_app::Handle>() else {
        responder.respond(response(None));
        return;
    };
    let (answer, reply) = std::sync::mpsc::sync_channel(1);
    let done = Reply::new(move |bytes| {
        let _ = answer.try_send(bytes);
    });
    if !shell.dispatch(zephium_app::Command::Home(Box::new(
        HomeCommand::ReadPicture { key, done },
    ))) {
        responder.respond(response(None));
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        responder.respond(response(
            reply
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok()
                .flatten(),
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_paths_only_accept_canonical_indices_and_destination_ids() {
        let search = SearchId(1).to_string();
        let id = "0123456789abcdef";
        let url = tauri::Url::parse(&reading_url(&search, id, 11)).unwrap();
        assert_eq!(reading_key(url.path()), Some((search.as_str(), id, 11)));
        for path in [
            format!("/reading/{search}/{id}/12"),
            format!("/reading/{search}/{id}/00"),
            format!("/reading/{search}/wrong/2"),
            format!("/reading/{search}/{id}/0/extra"),
        ] {
            assert!(reading_key(&path).is_none());
        }
    }
    #[test]
    fn only_panel_gets_canonical_preview_keys() {
        let window = 1_u64;
        let tab = ItemId::from(2);
        let path = format!("/{window}/{tab}");
        assert_eq!(
            request_key("panel", &tauri::http::Method::GET, &path, Some("v=3")),
            Some((window, tab, 3))
        );
        let restore = format!("/restore{path}");
        assert_eq!(
            request_key("main", &tauri::http::Method::GET, &restore, Some("v=3")),
            Some((window, tab, 3))
        );
        for label in ["content", "panel", "main-other"] {
            assert!(request_key(label, &tauri::http::Method::GET, &restore, Some("v=3")).is_none());
        }
        for label in ["main", "content", "panel-other", ""] {
            assert!(request_key(label, &tauri::http::Method::GET, &path, Some("v=3")).is_none());
        }
        for query in [None, Some("v=03"), Some("v=3&x=1"), Some("v=-1")] {
            assert!(request_key("panel", &tauri::http::Method::GET, &path, query).is_none());
        }
        assert!(request_key("panel", &tauri::http::Method::POST, &path, Some("v=3")).is_none());
        assert!(request_key("panel", &tauri::http::Method::GET, "/../2", Some("v=3")).is_none());
        assert!(home_key("panel", &tauri::http::Method::GET, &path, Some("v=3")).is_none());
        assert_eq!(response(None).status(), 404);
        assert_eq!(
            response(Some(vec![1])).headers()["Cache-Control"],
            "no-store"
        );
    }

    #[test]
    fn only_the_main_frame_reads_a_home_picture_named_exactly_as_written() {
        let key = PictureKey {
            profile: ProfileId::generate(),
            search: SearchId(0x2a),
            node: HomeNode::Page(ItemId::generate()),
            revision: 7,
        };
        let url = tauri::Url::parse(&home_picture_url(&key)).unwrap();
        let get = tauri::http::Method::GET;
        assert_eq!(
            home_key(super::super::MAIN_LABEL, &get, url.path(), url.query()),
            Some(key)
        );
        assert!(url.path().len() <= MAX_PATH_BYTES);
        for label in ["panel", "content", "main-other", ""] {
            assert!(
                home_key(label, &get, url.path(), url.query()).is_none(),
                "{label}"
            );
            assert!(
                request_key(label, &get, url.path(), url.query()).is_none(),
                "{label}"
            );
        }
        let main = super::super::MAIN_LABEL;
        let profile = key.profile.to_string();
        let lower = profile.to_lowercase();
        for (path, query) in [
            (url.path().to_owned(), Some("v=07")),
            (url.path().to_owned(), None),
            (url.path().to_owned(), Some("v=7&x=1")),
            (format!("{}/", url.path()), Some("v=7")),
            (format!("/home/{profile}/000000000000002a"), Some("v=7")),
            (
                format!("/home/{lower}/000000000000002a/results"),
                Some("v=7"),
            ),
            (format!("/home/{profile}/2a/results"), Some("v=7")),
            (
                format!("/home/{profile}/000000000000002a/place-2"),
                Some("v=7"),
            ),
            (
                format!("/home/{profile}/000000000000002a/../results"),
                Some("v=7"),
            ),
            (
                format!("/home/{profile}/{}", "a".repeat(MAX_PATH_BYTES)),
                Some("v=7"),
            ),
        ] {
            assert!(
                home_key(main, &get, &path, query).is_none(),
                "{path} {query:?}"
            );
        }
        assert!(home_key(main, &tauri::http::Method::POST, url.path(), url.query()).is_none());
    }
}
