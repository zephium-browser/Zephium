//! What can be put into the words by a part of its name: a file of the project
//! after `@`, and what the agent itself offers after a `/` in front.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use zephium_host::cards::outside::protocol as agent;
use zephium_ui::maker::Maker;
use zephium_ui::parts::ListRow;
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::*;

/// So many files of a project are known by name, and so many are offered.
const KNOWN: usize = 20_000;
const OFFERED: usize = 6;
/// What was read of a folder is good for this long.
const FRESH: Duration = Duration::from_secs(20);

/// The files of the folder that is spoken about.
#[derive(Default)]
pub(super) struct Names {
    folder: PathBuf,
    all: Rc<Vec<String>>,
    read: Option<Instant>,
    reading: Option<Task<()>>,
    /// The one the keys are on.
    at: usize,
    /// It was closed for this beginning.
    shut: Option<String>,
}

/// Every file by its path from the folder, the ones near its top first.
/// Hidden folders and what programs put there are left out.
fn names(folder: &Path) -> Vec<String> {
    const LEFT: &[&str] = &[
        "node_modules",
        "target",
        "dist",
        "build",
        "out",
        "vendor",
        "__pycache__",
        "venv",
        "Pods",
    ];
    let mut found = vec![];
    let mut next = std::collections::VecDeque::from([(folder.to_path_buf(), String::new())]);
    // A folder that never ends is left after as many steps.
    let mut steps = 0;
    while let Some((here, before)) = next.pop_front() {
        let Ok(inside) = std::fs::read_dir(&here) else {
            continue;
        };
        for entry in inside.flatten() {
            steps += 1;
            if found.len() == KNOWN || steps > KNOWN * 5 {
                return found;
            }
            let name = entry.file_name();
            let (Some(name), Ok(kind)) = (name.to_str(), entry.file_type()) else {
                continue;
            };
            let path = format!("{before}{name}");
            if kind.is_dir() && !name.starts_with('.') && !LEFT.contains(&name) {
                next.push_back((entry.path(), format!("{path}/")));
            } else if kind.is_file() && !name.contains(char::is_control) {
                found.push(path);
            }
        }
    }
    found
}

/// The best names for what was typed.
fn fitting<'a>(all: &'a [String], typed: &str) -> Vec<&'a String> {
    let typed = typed.to_lowercase();
    let mut found: Vec<(u8, usize, &String)> = all
        .iter()
        .filter_map(|path| {
            let low = path.to_lowercase();
            let name = low.rsplit('/').next().unwrap_or(&low);
            let rank = match () {
                () if name.starts_with(&typed) => 0,
                () if name.contains(&typed) => 1,
                () if low.contains(&typed) => 2,
                () => return None,
            };
            Some((rank, path.len(), path))
        })
        .collect();
    let best = OFFERED.min(found.len());
    if best < found.len() {
        found.select_nth_unstable(best);
        found.truncate(best);
    }
    found.sort_unstable();
    found.into_iter().map(|(.., path)| path).collect()
}

/// Something that fits what is typed.
#[derive(Clone)]
struct Fits {
    sign: Sign,
    name: SharedString,
    about: SharedString,
    /// What takes the place of what was typed.
    puts: String,
}

impl Fits {
    fn file(path: &str) -> Self {
        let (within, name) = path.rsplit_once('/').unwrap_or(("", path));
        Self {
            sign: Sign::File,
            name: name.to_owned().into(),
            about: within.to_owned().into(),
            puts: path.to_owned(),
        }
    }
    fn offered(offer: &agent::Offer, maker: Maker) -> Self {
        let before = match maker {
            Maker::OpenAi => '$',
            _ => '/',
        };
        Self {
            sign: Sign::Code,
            name: offer.name.clone().into(),
            about: offer.about.clone().into(),
            puts: format!("{before}{}", offer.name),
        }
    }
}

/// What it offers that fits, what begins so first.
fn offered<'a>(all: &'a [agent::Offer], typed: &str) -> Vec<&'a agent::Offer> {
    let typed = typed.to_lowercase();
    let mut found: Vec<_> = all
        .iter()
        .filter_map(|offer| {
            let name = offer.name.to_lowercase();
            let at = name.find(&typed)?;
            Some((at > 0, offer))
        })
        .collect();
    found.sort_by_key(|(within, _)| *within);
    found.truncate(OFFERED);
    found.into_iter().map(|(_, offer)| offer).collect()
}

/// Where the name that is being typed begins, and what there is of it.
fn begun(words: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = words.get(..cursor)?;
    if let Some(typed) = before.strip_prefix('/') {
        return (!typed.contains(char::is_whitespace) && typed.len() < 128).then_some((0, typed));
    }
    let from = before.rfind('@')?;
    let typed = &before[from + 1..];
    let alone = before[..from]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || c == '(');
    (alone && !typed.contains(char::is_whitespace) && typed.len() < 128).then_some((from, typed))
}

impl Shell {
    fn session_folder(&self) -> Option<PathBuf> {
        match (&self.working.new, self.working.chosen) {
            (Some(new), _) => new.folder.clone(),
            (None, Some(card)) => self.working.live.get(&card)?.folder.clone(),
            _ => None,
        }
    }

    /// Who is spoken to, and what they said they can be told. Before the first
    /// word that is known from another one of the same maker.
    fn session_offers(&self, cx: &gpui::App) -> Option<(Maker, Vec<agent::Offer>)> {
        let layer = self.session_layer.read(cx);
        let own = self.working.chosen.filter(|_| self.working.new.is_none());
        let own = own.and_then(|card| layer.work(card));
        let maker = match (&self.working.new, own) {
            (Some(new), _) => super::known(&new.provider).0,
            (None, own) => own?.maker,
        };
        let others = layer.works.iter().filter(|w| w.maker == maker);
        let mut all = own.into_iter().chain(others);
        let offers = all.find(|w| !w.facts.offers.is_empty())?;
        Some((maker, offers.facts.offers.clone()))
    }

    /// What fits what is typed, while a name is being typed.
    fn fits_typed(&self, cx: &gpui::App) -> Vec<Fits> {
        let Some(field) = &self.working.field else {
            return vec![];
        };
        let input = field.input.read(cx);
        let words = input.value();
        let Some((_, typed)) = begun(&words, input.cursor()) else {
            return vec![];
        };
        if self.working.names.shut.as_deref() == Some(typed) {
            return vec![];
        }
        if words.starts_with('/') {
            let Some((maker, all)) = self.session_offers(cx) else {
                return vec![];
            };
            let fit = offered(&all, typed).into_iter();
            return fit.map(|o| Fits::offered(o, maker)).collect();
        }
        let fit = fitting(&self.working.names.all, typed).into_iter();
        fit.map(|path| Fits::file(path)).collect()
    }

    /// Reads the names once somebody begins to type one.
    pub(super) fn look_for_names(&mut self, cx: &mut Context<Self>) {
        let typing = self.working.field.as_ref().is_some_and(|f| {
            let input = f.input.read(cx);
            let words = input.value();
            begun(&words, input.cursor()).is_some() && !words.starts_with('/')
        });
        self.working.names.at = 0;
        let Some(folder) = self.session_folder().filter(|_| typing) else {
            self.working.names.shut = None;
            return;
        };
        let names = &mut self.working.names;
        let fresh = names.read.is_some_and(|at| at.elapsed() < FRESH);
        if names.folder == folder && (fresh || names.reading.is_some()) {
            return;
        }
        if names.folder != folder {
            names.all = Rc::default();
            names.folder = folder.clone();
        }
        names.reading = Some(cx.spawn(async move |this, cx| {
            let all = tokio::task::spawn_blocking(move || self::names(&folder)).await;
            let _ = this.update(cx, |s, cx| {
                let names = &mut s.working.names;
                names.all = Rc::new(all.unwrap_or_default());
                names.read = Some(Instant::now());
                names.reading = None;
                cx.notify();
            });
        }));
    }

    /// Keys that go through the offered names. True where one was meant.
    pub(super) fn names_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let offered = self.fits_typed(cx);
        if offered.is_empty() {
            return false;
        }
        let names = &mut self.working.names;
        match key {
            "down" => names.at = (names.at + 1) % offered.len(),
            "up" => names.at = (names.at + offered.len() - 1) % offered.len(),
            "enter" | "tab" => {
                let at = names.at.min(offered.len() - 1);
                self.put_name(&offered[at].puts, window, cx);
            }
            "escape" => {
                let field = self.working.field.as_ref();
                let typed = field.and_then(|f| {
                    let input = f.input.read(cx);
                    begun(&input.value(), input.cursor()).map(|(_, typed)| typed.to_owned())
                });
                self.working.names.shut = typed;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn put_name(&mut self, puts: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.working.field else {
            return;
        };
        let (words, cursor) = {
            let input = field.input.read(cx);
            (input.value(), input.cursor())
        };
        let Some((from, _)) = begun(&words, cursor) else {
            return;
        };
        let rest = words[cursor..].trim_start();
        let before = format!("{}{puts} ", &words[..from]);
        self.set_field_at(format!("{before}{rest}"), before.len(), window, cx);
    }

    pub(super) fn names_part(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offered = self.fits_typed(cx);
        if offered.is_empty() {
            return None;
        }
        let look = cx.look();
        let at = self.working.names.at.min(offered.len() - 1);
        let rows = offered.into_iter().enumerate().map(|(i, fits)| {
            let sign = Glyph::new(fits.sign).size(size::icon_m());
            let row = ListRow::new(("session-name", i), fits.name)
                .lead(sign.color(look.ink.secondary))
                .slim(true)
                .chosen(i == at)
                .on_press(self.on_shell(cx, move |s, w, cx| s.put_name(&fits.puts, w, cx)));
            match fits.about.is_empty() {
                true => row,
                false => row.detail(fits.about),
            }
        });
        Some(
            div()
                .flex()
                .flex_col()
                .pb(space::s4())
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_begun_where_a_word_begins() {
        assert_eq!(begun("look at @li", 11), Some((8, "li")));
        assert_eq!(begun("@", 1), Some((0, "")));
        assert_eq!(begun("ada@example", 11), None);
        assert_eq!(begun("@list and", 9), None);
        assert_eq!(begun("/rev", 4), Some((0, "rev")));
        assert_eq!(begun("/review it", 10), None);
        assert_eq!(begun("in /src", 7), None);
        // Not within a letter.
        assert_eq!(begun("@ü", 2), None);
    }

    #[test]
    fn what_begins_so_is_offered_first() {
        let offer = |name: &str| agent::Offer {
            name: name.into(),
            about: String::new(),
            skill: false,
        };
        let all = [offer("pr-review"), offer("Review"), offer("init")];
        let fit: Vec<_> = offered(&all, "re").iter().map(|o| o.name.clone()).collect();
        assert_eq!(fit, ["Review", "pr-review"]);
    }

    #[test]
    fn the_nearest_names_come_first() {
        let all: Vec<String> = [
            "src/lists/index.ts",
            "src/list.ts",
            "docs/old-list.md",
            "a.ts",
        ]
        .map(String::from)
        .into();
        let fit = fitting(&all, "List");
        assert_eq!(
            fit,
            ["src/list.ts", "docs/old-list.md", "src/lists/index.ts"]
        );
    }

    #[test]
    fn what_programs_put_there_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        for path in [
            "src/a.ts",
            "node_modules/x/b.ts",
            ".git/config",
            "README.md",
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let mut found = names(dir.path());
        found.sort();
        assert_eq!(found, ["README.md", "src/a.ts"]);
    }
}
