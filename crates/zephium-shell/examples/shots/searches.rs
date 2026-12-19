//! Searches for the shots, replayed from recordings through the same parser
//! as real ones.
//!
//! `SHOTS_SEARCHES` names others, one after another, as
//! `mode|words|file;mode|words|file`; with `SHOTS_READ` set, the pages and
//! pictures behind them are read as the app reads them. `SHOTS_KEYS` is
//! pressed on the map afterwards.

use std::path::PathBuf;
use std::sync::Arc;

use zephium_search::{replay, Error, Kind, Mode as Kept, Pictures, Request, Subject};
use zephium_shell::search::Mode;

pub struct Recorded {
    pub mode: Mode,
    pub words: String,
    pub found: Result<Arc<Subject>, Error>,
}

fn kept(mode: Mode) -> Kept {
    match mode {
        Mode::Shopping => Kept::Shopping,
        Mode::Companies => Kept::Companies,
        Mode::People => Kept::People,
        Mode::Finance => Kept::Finance,
        Mode::Research => Kept::Research,
        Mode::Everything | Mode::Pictures => Kept::Everything,
    }
}

pub fn recorded(mode: Mode, words: &str, file: &PathBuf) -> anyhow::Result<Recorded> {
    let bytes = std::fs::read(file)?;
    let mut request = Request::new(words, kept(mode));
    if mode == Mode::Pictures {
        request.parts = vec![Kind::Image];
    }
    let found = replay(request, [bytes.as_slice()], |_| {}).map(Arc::new);
    Ok(Recorded {
        mode,
        words: words.to_owned(),
        found,
    })
}

fn sample(mode: Mode) -> anyhow::Result<Recorded> {
    let name = mode.name().to_lowercase();
    let file = format!(
        "{}/../zephium-search/examples/recordings/{name}.sse",
        env!("CARGO_MANIFEST_DIR")
    );
    recorded(mode, "Lume", &file.into())
}

pub fn one(mode: Mode) -> anyhow::Result<Vec<Recorded>> {
    if let Ok(named) = std::env::var("SHOTS_SEARCHES") {
        return named
            .split(';')
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                let mut parts = s.split('|');
                let (mode, words, file) = (parts.next(), parts.next(), parts.next());
                let mode = Mode::ALL
                    .into_iter()
                    .find(|m| mode.is_some_and(|n| m.name().eq_ignore_ascii_case(n)))
                    .unwrap_or_default();
                match file {
                    Some(file) => recorded(mode, words.unwrap_or_default(), &file.into()),
                    None => Ok(Recorded {
                        mode,
                        words: words.unwrap_or_default().into(),
                        found: Err(Error::Offline),
                    }),
                }
            })
            .collect();
    }
    Ok(vec![sample(mode)?])
}

/// As many searches as someone makes in a day.
pub fn many() -> anyhow::Result<Vec<Recorded>> {
    (0..20).map(|i| sample(Mode::ALL[i % 6])).collect()
}

pub fn failed() -> Vec<Recorded> {
    vec![Recorded {
        mode: Mode::Everything,
        words: "Lume".into(),
        found: Err(Error::Offline),
    }]
}

pub fn nothing() -> anyhow::Result<Vec<Recorded>> {
    let empty = "event: start\ndata: {\"search\":\"s\",\"expect\":[\"web\"]}\n\nevent: done\ndata: {\"cost\":{}}\n\n";
    let found = replay(
        Request::new("qwrtpsdfg lkjhg", Kept::Everything),
        [empty.as_bytes()],
        |_| {},
    );
    Ok(vec![Recorded {
        mode: Mode::Everything,
        words: "qwrtpsdfg lkjhg".into(),
        found: found.map(Arc::new),
    }])
}

pub fn reader() -> Option<Pictures> {
    use zephium_public_fetch::{PublicReader, RouteSource};
    std::env::var_os("SHOTS_READ")?;
    let routes = RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let mut ready = routes.changed();
    tokio::runtime::Handle::current().block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), ready.changed()).await;
    });
    Some(Pictures::new(&PublicReader::new(
        Default::default(),
        routes,
    )))
}

pub fn keys() -> Vec<String> {
    let keys = std::env::var("SHOTS_KEYS").unwrap_or_default();
    keys.split_whitespace().map(str::to_owned).collect()
}
