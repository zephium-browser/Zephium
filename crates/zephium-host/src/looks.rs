//! How a site looks to them: ready looks and ones written for them, kept per
//! profile and site. A look that was only tried lasts until its site is left.

use crate::owner::{Owner, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};
use zephium_core::{ids::ProfileId, ports::engine::MAX_PAGE_STYLE_BYTES};
use zephium_page_assist::{css, guard};

pub const MOST_A_SITE: usize = 12;
/// Sites that may keep looks.
const MOST_SITES: usize = 200;
const MOST_FILE: u64 = 4 * 1024 * 1024;
const MOST_NAME: usize = 48;

const SAVE: &str = "Couldn’t save this look.";
const FULL: &str = "This site has twelve looks. Take one away first.";
const HEAVY: &str = "These looks are too much for one page together. Turn one off first.";
const BIG: &str = "This look is too long. Make it shorter.";
const FORBIDDEN: &str =
    "A look can’t load anything or add words: leave out url(), @import, comments and escapes.";
const MALFORMED: &str = "This look isn’t well formed. Check its brackets.";
const EMPTY: &str =
    "Nothing of this look can be used. Write plain rules for colours, type and space.";
const HIDES: &str = "This would only hide the page itself.";
const NAMELESS: &str = "Give the look a short name.";
pub(crate) const GONE: &str = "This look is gone.";
const NOWHERE: &str = "Looks can be changed on web pages.";

/// One that needs nothing written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ready {
    Dark,
    Larger,
    Calm,
    Words,
}

impl Ready {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Larger, Self::Calm, Self::Words];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Larger => "larger",
            Self::Calm => "calm",
            Self::Words => "words",
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Larger => "Larger text",
            Self::Calm => "Calm",
            Self::Words => "Only the words",
        }
    }
    /// Ours, not a proposal: it needs more than the validator admits.
    const fn css(self) -> &'static str {
        match self {
            Self::Dark => include_str!("looks/dark.css"),
            Self::Larger => include_str!("looks/larger.css"),
            Self::Calm => include_str!("looks/calm.css"),
            Self::Words => include_str!("looks/words.css"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub ready: Option<Ready>,
    pub on: bool,
    #[serde(default = "yes")]
    pub kept: bool,
    /// Empty for a ready one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    css: String,
}

fn yes() -> bool {
    true
}

impl Look {
    fn css(&self) -> &str {
        match self.ready {
            Some(ready) => ready.css(),
            None => &self.css,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteLooks {
    pub looks: Vec<Look>,
    /// Off for now, all of them.
    pub off: bool,
}

impl SiteLooks {
    fn sheet(&self) -> String {
        let on = self.looks.iter().filter(|look| look.on && !self.off);
        on.map(Look::css).collect::<Vec<_>>().join("\n")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookState {
    pub sites: BTreeMap<String, SiteLooks>,
}

impl LookState {
    /// The looks of the site `url` is on.
    pub fn of(&self, url: &str) -> Option<&SiteLooks> {
        self.sites.get(&site(url)?)
    }
    /// What each site with something on wears.
    pub(crate) fn sheets(&self) -> impl Iterator<Item = (String, Arc<str>)> + '_ {
        self.sites.iter().filter_map(|(site, looks)| {
            let sheet = looks.sheet();
            (!sheet.is_empty()).then(|| (site.clone(), sheet.into()))
        })
    }
}

/// The site a look on this page belongs to.
pub fn site(url: &str) -> Option<String> {
    zephium_product::sites::site_of(url)
}

#[derive(Clone, Debug)]
pub enum LookAsk {
    /// Puts a ready look on, to be tried.
    Ready {
        url: String,
        ready: Ready,
    },
    /// Puts written rules on, to be tried. `id` is the caller's, to name it by.
    Put {
        url: String,
        id: String,
        name: String,
        css: String,
    },
    Keep {
        site: String,
        id: String,
    },
    Switch {
        site: String,
        id: String,
        on: bool,
    },
    Remove {
        site: String,
        id: String,
    },
    /// All of a site's off for now, or on again.
    Off {
        site: String,
        off: bool,
    },
    /// No page is on the site any more: what was only tried goes.
    Left {
        site: String,
    },
}

/// Gives a site's sheet to the pages; an empty one takes it off.
pub(crate) type Wear = Box<dyn Fn(&str, Arc<str>) + Send>;
pub type Looks = Owner<LookAsk, LookState>;

pub(crate) fn file(root: &Path, profile: ProfileId) -> PathBuf {
    root.join(format!("looks-{profile}.json"))
}

pub(crate) fn forget(root: &Path, profile: ProfileId) -> bool {
    match std::fs::remove_file(file(root, profile)) {
        Ok(()) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// What was kept. Written rules pass the validator again.
pub(crate) fn load(path: &Path) -> LookState {
    let mut words = String::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(MOST_FILE).read_to_string(&mut words));
    let sites: BTreeMap<String, Vec<Look>> = read
        .ok()
        .and_then(|_| serde_json::from_str(&words).ok())
        .unwrap_or_default();
    let sites = sites.into_iter().take(MOST_SITES).map(|(site, mut looks)| {
        looks.retain_mut(|look| {
            look.kept = true;
            if look.ready.is_some() {
                look.css.clear();
                return true;
            }
            css::validate(&look.css)
                .map(|admitted| look.css = admitted.css)
                .is_ok()
        });
        looks.truncate(MOST_A_SITE);
        (site, SiteLooks { looks, off: false })
    });
    LookState {
        sites: sites.filter(|(_, site)| !site.looks.is_empty()).collect(),
    }
}

fn kept(state: &LookState) -> BTreeMap<&str, Vec<&Look>> {
    let sites = state.sites.iter().map(|(site, looks)| {
        let kept: Vec<_> = looks.looks.iter().filter(|look| look.kept).collect();
        (site.as_str(), kept)
    });
    sites.filter(|(_, looks)| !looks.is_empty()).collect()
}

fn save(path: &Path, state: &LookState) -> Result<()> {
    let sites = kept(state);
    if sites.len() > MOST_SITES {
        return Err("Too many sites have looks. Take some away first.");
    }
    let words = serde_json::to_vec(&sites).map_err(|_| SAVE)?;
    if words.len() as u64 > MOST_FILE {
        return Err("Too many looks are kept. Take some away first.");
    }
    let dir = path.parent().ok_or(SAVE)?;
    let mut new = tempfile::NamedTempFile::new_in(dir).map_err(|_| SAVE)?;
    new.write_all(&words)
        .and_then(|()| new.as_file().sync_all())
        .map_err(|_| SAVE)?;
    new.persist(path).map(drop).map_err(|_| SAVE)
}

/// Written rules as they may be worn.
pub(crate) fn admit(
    input: &str,
    outline: Option<&zephium_page_assist::outline::Outline>,
) -> Result<String> {
    use css::Rejection as R;
    let admitted = css::validate(input).map_err(|why| match why {
        R::TooLarge => BIG,
        R::Forbidden => FORBIDDEN,
        R::Malformed => MALFORMED,
        R::Empty => EMPTY,
    })?;
    let guarded = guard::guard(&admitted, outline).ok_or(HIDES)?;
    Ok(guarded.css)
}

fn named(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let fine = !name.is_empty()
        && name.chars().count() <= MOST_NAME
        && !name.chars().any(char::is_control);
    fine.then_some(name).ok_or(NAMELESS)
}

/// Adds or replaces one look of a site, on.
fn put(state: &mut LookState, site: String, mut look: Look) -> Result<()> {
    let site = state.sites.entry(site).or_default();
    site.off = false;
    match site.looks.iter().position(|known| known.id == look.id) {
        Some(at) => {
            look.kept = site.looks[at].kept;
            site.looks[at] = look;
        }
        None if site.looks.len() >= MOST_A_SITE => return Err(FULL),
        None => site.looks.push(look),
    }
    Ok(())
}

fn change(state: &LookState, ask: LookAsk) -> Result<(String, LookState)> {
    let mut next = state.clone();
    let site = match ask {
        LookAsk::Ready { url, ready } => {
            let site = self::site(&url).ok_or(NOWHERE)?;
            let look = Look {
                id: ready.id().into(),
                name: ready.name().into(),
                ready: Some(ready),
                on: true,
                kept: false,
                css: String::new(),
            };
            put(&mut next, site.clone(), look)?;
            site
        }
        LookAsk::Put { url, id, name, css } => {
            let site = self::site(&url).ok_or(NOWHERE)?;
            if id.is_empty() || id.len() > 64 || Ready::ALL.iter().any(|r| r.id() == id) {
                return Err(GONE);
            }
            let look = Look {
                id,
                name: named(&name)?,
                ready: None,
                on: true,
                kept: false,
                css: admit(&css, None)?,
            };
            put(&mut next, site.clone(), look)?;
            site
        }
        LookAsk::Keep { site, id } => {
            one(&mut next, &site, &id)?.kept = true;
            site
        }
        LookAsk::Switch { site, id, on } => {
            one(&mut next, &site, &id)?.on = on;
            if on {
                next.sites.get_mut(&site).ok_or(GONE)?.off = false;
            }
            site
        }
        LookAsk::Remove { site, id } => {
            one(&mut next, &site, &id)?;
            let looks = &mut next.sites.get_mut(&site).ok_or(GONE)?.looks;
            looks.retain(|look| look.id != id);
            site
        }
        LookAsk::Off { site, off } => {
            next.sites.get_mut(&site).ok_or(GONE)?.off = off;
            site
        }
        LookAsk::Left { site } => {
            if let Some(looks) = next.sites.get_mut(&site) {
                looks.looks.retain(|look| look.kept);
                looks.off = false;
            }
            site
        }
    };
    if next.sites.get(&site).is_some_and(|s| s.looks.is_empty()) {
        next.sites.remove(&site);
    }
    if next
        .sites
        .get(&site)
        .is_some_and(|s| s.sheet().len() > MAX_PAGE_STYLE_BYTES)
    {
        return Err(HEAVY);
    }
    Ok((site, next))
}

fn one<'a>(state: &'a mut LookState, site: &str, id: &str) -> Result<&'a mut Look> {
    let looks = state.sites.get_mut(site).ok_or(GONE)?;
    looks.looks.iter_mut().find(|l| l.id == id).ok_or(GONE)
}

/// One change: saved first, then worn.
fn apply(ask: LookAsk, old: &LookState, path: Option<&Path>, wear: &Wear) -> Result<LookState> {
    let (site, next) = change(old, ask)?;
    if let Some(path) = path
        && kept(old) != kept(&next)
    {
        save(path, &next)?;
    }
    let sheet = |state: &LookState| {
        state
            .sites
            .get(&site)
            .map(SiteLooks::sheet)
            .unwrap_or_default()
    };
    let worn = sheet(&next);
    if worn != sheet(old) {
        wear(&site, worn.into());
    }
    Ok(next)
}

/// `path` is none where nothing may be written down.
pub(crate) fn new(path: Option<PathBuf>, wear: Wear) -> Looks {
    let initial = path.as_deref().map(load).unwrap_or_default();
    Owner::new(initial, move |ask, old| {
        apply(ask, old, path.as_deref(), &wear)
    })
}

#[cfg(test)]
mod tests;
