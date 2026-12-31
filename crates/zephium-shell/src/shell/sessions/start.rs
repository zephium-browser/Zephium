//! Starting an agent: who, where, and the first words.

use std::path::PathBuf;

use zephium_host::cards::outside::{protocol as agent, Begins};

use zephium_ui::sign::Sign;

use super::live::Key;
use super::*;

/// Something that goes along with what is said.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell) enum Given {
    Card {
        card: CardId,
        title: SharedString,
        sign: Sign,
    },
    File(PathBuf),
    /// One thing on a page that was pointed at.
    Spot {
        page: CardId,
        title: SharedString,
        label: SharedString,
        /// The same for who it goes to.
        words: SharedString,
    },
}

/// All that it takes to start one.
pub(super) struct Starting {
    /// None where nobody chose: apart from what lies there, if anything does.
    pub place: Option<agent::Place>,
    pub provider: agent::Provider,
    pub folder: PathBuf,
    pub launch: agent::Launch,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// How much it may do, where that is not as it was set last.
    pub mode: Option<agent::ModeId>,
    /// How much that will be where nobody said it, as far as it is known.
    pub begins: Option<agent::ModeId>,
    pub words: String,
    pub given: Vec<Given>,
    /// The one this goes on from, and what was said in it.
    pub instead: Option<(Key, Vec<agent::Item>)>,
    pub at: Option<Point>,
}

/// One that is about to be started, while its first words are typed.
#[derive(Clone)]
pub(in crate::shell) struct New {
    pub place: Option<agent::Place>,
    pub provider: agent::Provider,
    pub folder: Option<PathBuf>,
    /// It begins in a new folder that is made for it.
    pub fresh: bool,
    /// How much it may do, if that was said for this one.
    pub mode: Option<agent::ModeId>,
    /// How it would begin there, once that was looked at.
    pub begins: Option<Begins>,
    /// The place that is kept for it on the canvas.
    pub at: Option<Rect>,
    /// What was begun in that folder in a terminal, the newest first.
    pub found: Vec<agent::FoundSession>,
}

impl New {
    pub fn begin(provider: agent::Provider, folder: Option<PathBuf>, fresh: bool) -> Self {
        Self {
            place: None,
            provider,
            folder,
            fresh,
            mode: None,
            begins: None,
            at: None,
            found: vec![],
        }
    }

    /// What it can be told before it begins. All of it may be told to one
    /// that runs, with what that means beside it.
    pub(super) fn modes(&self) -> Vec<agent::ModeId> {
        let may = self.begins.as_ref().is_some_and(|b| b.may);
        let named: &[&str] = match self.provider {
            _ if self.begins.is_none() => &[],
            agent::Provider::Codex => &["ask", "edits", "plan", "read_only"],
            agent::Provider::Claude => &["ask", "edits", "plan"],
            agent::Provider::Acp { .. } => &[],
        };
        let named = named.iter().filter(|m| may || **m != "edits");
        named.map(|m| agent::ModeId((*m).into())).collect()
    }
}

/// The repository a page is about, as "owner/name".
fn repository(url: &str) -> Option<String> {
    const HOSTS: &[&str] = &["github.com", "gitlab.com", "codeberg.org", "bitbucket.org"];
    let url = url::Url::parse(url).ok()?;
    if !HOSTS.contains(&url.host_str()?) {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|p| !p.is_empty());
    let (owner, name) = (parts.next()?, parts.next()?);
    Some(format!("{owner}/{name}").to_lowercase())
}

/// Whether a folder holds this repository: by what it says itself, or by its
/// name where it says nothing.
fn keeps(folder: &std::path::Path, repository: &str) -> bool {
    use std::io::Read as _;
    let mut says = String::new();
    let told = std::fs::File::open(folder.join(".git/config"))
        .and_then(|f| f.take(64 << 10).read_to_string(&mut says));
    let says = says.to_lowercase();
    if told.is_ok() && says.contains("url =") {
        let ends = |c: Option<char>| c.is_none_or(|c| c == '.' || c.is_whitespace());
        return says.match_indices(repository).any(|(at, found)| {
            says[..at].ends_with(['/', ':']) && ends(says[at + found.len()..].chars().next())
        });
    }
    let name = folder.file_name().and_then(|n| n.to_str());
    let theirs = repository.rsplit('/').next();
    name.zip(theirs)
        .is_some_and(|(name, theirs)| name.eq_ignore_ascii_case(theirs))
}

impl Shell {
    /// Finds out once which of them are on this computer.
    pub(in crate::shell) fn find_agents(&mut self, cx: &mut Context<Self>) {
        if self.working.finding.is_some() {
            return;
        }
        self.working.finding = Some(cx.spawn(async move |this, cx| {
            let found = tokio::task::spawn_blocking(|| agent::installed(&Default::default())).await;
            let _ = this.update(cx, |s, cx| {
                s.working.installed = found.unwrap_or_default();
                let others = s.working.installed.clone();
                s.session_layer.update(cx, |l, _| l.knows(others));
                cx.notify();
            });
        }));
    }

    /// Opens the field for a new one, with what is chosen on the canvas.
    pub(in crate::shell) fn begin_session(
        &mut self,
        provider: agent::Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(&self.working.new, Some(new) if new.provider == provider) {
            self.end_begin(window, cx);
            return;
        }
        let given = self.chosen_things(cx);
        self.begin_with(provider, given, String::new(), window, cx);
    }

    /// The same with what goes along, and with words that were said already.
    pub(in crate::shell) fn begin_with(
        &mut self,
        provider: agent::Provider,
        given: Vec<Given>,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (folder, fresh) = self.folder_for(&provider, &given);
        if self.place != Place::Canvas && !self.come_back(cx) {
            return;
        }
        self.choose_session(None, window, cx);
        // Its place is kept from now on, and it begins right there.
        let none = CardId::from(0);
        let at = self.place_by(&given, none, cx);
        let at = at.unwrap_or_else(|| self.free_place(none, cx));
        let at = super::section::room_at(at);
        self.working.new = Some(New {
            at: Some(at),
            ..New::begin(provider, folder, fresh)
        });
        self.tell_begins(cx);
        self.view_to(at, self.around(&given), true, cx);
        self.look_begins(cx);
        self.working.unsent = Some((words, given));
        self.open_words(window, cx);
        cx.notify();
    }

    /// The folder a new one belongs to, and whether it begins in a new one:
    /// the folder of the repository its pages are about, or the one somebody
    /// worked in last here.
    fn folder_for(&self, provider: &agent::Provider, given: &[Given]) -> (Option<PathBuf>, bool) {
        let live = self.working.live.values();
        let mut here: Vec<_> = live
            .filter_map(|l| Some((l.provider == *provider, l.key.run.bytes(), l.home.clone()?)))
            .collect();
        here.sort_by_key(|(same, run, _)| std::cmp::Reverse((*same, *run)));
        let of: Vec<_> = given
            .iter()
            .filter_map(|g| match g {
                Given::Card { card, .. } => repository(self.store.address(*card)?),
                _ => None,
            })
            .collect();
        if of.is_empty() {
            let last = here.into_iter().next().map(|(.., folder)| folder);
            let fresh = last.is_none();
            return (last, fresh);
        }
        let mut known = here
            .iter()
            .map(|(.., folder)| folder)
            .chain(&self.working.folder)
            .chain(&self.working.folders);
        let theirs = known.find(|folder| of.iter().any(|of| keeps(folder, of)));
        (theirs.cloned(), false)
    }

    /// The folders that can be chosen without looking for them.
    pub(super) fn folders(&self) -> Vec<PathBuf> {
        /// More than these are looked for.
        const FEW: usize = 6;
        let new = self.working.new.as_ref();
        let live = self.working.live.values();
        let mut all: Vec<PathBuf> = new
            .and_then(|n| n.folder.clone())
            .into_iter()
            .chain(live.filter_map(|l| l.home.clone()))
            .chain(self.working.folder.clone())
            .chain(self.working.folders.iter().cloned())
            .collect();
        let mut seen = HashSet::new();
        all.retain(|f| seen.insert(f.clone()));
        all.truncate(FEW);
        all
    }

    pub(super) fn works_for(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if let Some(new) = &mut self.working.new {
            new.fresh = folder.is_none();
            new.folder = folder;
        }
        self.look_begins(cx);
        cx.notify();
    }

    pub(super) fn works_at(&mut self, place: Option<agent::Place>, cx: &mut Context<Self>) {
        if let Some(new) = &mut self.working.new {
            new.place = place;
        }
        self.look_begins(cx);
        cx.notify();
    }

    /// Looks how the next one would begin where it is to work, so that the
    /// field says it before it does.
    pub(super) fn look_begins(&mut self, cx: &mut Context<Self>) {
        let Some(new) = &mut self.working.new else {
            return;
        };
        new.begins = None;
        new.found.clear();
        let Some(folder) = new.folder.clone() else {
            // Nothing lies in one that is made for it.
            new.begins = new.fresh.then(|| Begins {
                freely: agent::reads_little(&new.provider),
                may: true,
            });
            return;
        };
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        let (provider, place) = (new.provider.clone(), new.place);
        cx.spawn(async move |this, cx| {
            let begins = outside
                .begins(provider.clone(), folder.clone(), place)
                .await;
            let here = |s: &mut Self, cx: &mut Context<Self>, told: &mut dyn FnMut(&mut New)| {
                let new = s.working.new.as_mut().filter(|n| {
                    n.folder.as_ref() == Some(&folder) && n.place == place && n.provider == provider
                });
                if let Some(new) = new {
                    told(new);
                    cx.notify();
                }
            };
            let mut begins = Some(begins);
            let _ = this.update(cx, |s, cx| {
                here(s, cx, &mut |new| new.begins = begins.take())
            });
            // Reading what lies in a folder takes longer, and nothing waits
            // for it.
            let mut found = outside.in_terminal(folder.clone()).await;
            found.retain(|f| !f.running_elsewhere && f.folder_exists);
            let _ = this.update(cx, |s, cx| {
                here(s, cx, &mut |new| new.found = std::mem::take(&mut found))
            });
        })
        .detach();
    }

    /// How much the next one may do from its first word on.
    pub(in crate::shell) fn begins_as(&self, new: &New) -> Option<agent::ModeId> {
        let begins = new.begins.as_ref()?;
        let said = new.mode.clone().or(self.working.set(&new.provider).mode);
        let said = said.filter(|m| new.modes().contains(m));
        let by_itself = || match begins.freely {
            true => "edits",
            false => "ask",
        };
        Some(said.unwrap_or_else(|| agent::ModeId(by_itself().into())))
    }

    /// Sets the next one before it begins, as one that runs.
    pub(super) fn configure_new(&mut self, change: agent::ConfigChange, cx: &mut Context<Self>) {
        let Some(new) = &mut self.working.new else {
            return;
        };
        if let agent::ConfigChange::Mode(mode) = &change {
            new.mode = Some(mode.clone());
        }
        let provider = new.provider.clone();
        self.working.keep_set(&provider, &change);
        cx.notify();
    }

    /// As if they had worked in these, and in the first of them in a terminal.
    #[cfg(test)]
    pub(in crate::shell) fn knows_folders(&mut self, within: &str, names: &[&str]) {
        let folders = names.iter().map(|n| PathBuf::from(within).join(n));
        self.working.folders = folders.collect();
        let first = self.working.folders.first().cloned();
        let began = |provider, title: &str, hours: i64| agent::FoundSession {
            provider,
            native: agent::NativeId(title.into()),
            title: title.into(),
            folder: first.clone().unwrap_or_default(),
            branch: None,
            updated_at: (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(hours))
                .to_string(),
            running_elsewhere: false,
            folder_exists: true,
        };
        if let Some(new) = &mut self.working.new {
            (new.folder, new.fresh) = (first.clone(), false);
            new.found = vec![
                began(
                    agent::Provider::Codex,
                    "Why the first picture comes late",
                    3,
                ),
                began(agent::Provider::Claude, "Prices in two currencies", 30),
            ];
        }
    }

    /// Goes on here with what was begun in a terminal.
    pub(super) fn take_up(&mut self, found: agent::FoundSession, cx: &mut Context<Self>) {
        let (Some(outside), Some(new)) = (self.connected.outside.clone(), &self.working.new) else {
            return;
        };
        if std::mem::replace(&mut self.working.starting, true) {
            return;
        }
        let at = new.at.map(|at| at.origin);
        let scope = self.store.scope().0;
        cx.spawn(async move |this, cx| {
            let taken = outside.take_up(scope, found).await;
            let _ = this.update(cx, |s, cx| {
                s.working.starting = false;
                match taken {
                    Ok(key) => {
                        s.working.new = None;
                        let come = Come {
                            card: key.card,
                            at,
                            before: key.card,
                            follows: true,
                            plain: false,
                            given: vec![],
                        };
                        s.session_started(key, None, come, cx);
                    }
                    Err(_) => s.notice(
                        "It could not go on here. Is it still open in the terminal?",
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lets the layer draw the one that is about to begin.
    pub(in crate::shell) fn tell_begins(&mut self, cx: &mut Context<Self>) {
        let none = CardId::from(0);
        if self.working.new.as_ref().is_some_and(|n| n.at.is_none()) {
            let at = super::section::room_at(self.free_place(none, cx));
            if let Some(new) = &mut self.working.new {
                new.at = Some(at);
            }
        }
        let begins = self.working.new.as_ref().and_then(|new| {
            let (maker, who) = known(&new.provider);
            let about = match &new.folder {
                _ if new.fresh => "A new folder".into(),
                Some(folder) => folder.file_name().map_or_else(Default::default, |name| {
                    SharedString::from(name.to_string_lossy().into_owned())
                }),
                None => SharedString::default(),
            };
            Some(super::layer::Begins {
                maker,
                who,
                about,
                at: new.at?,
            })
        });
        if self.session_layer.read(cx).begins != begins {
            self.session_layer.update(cx, |l, cx| {
                l.begins = begins;
                cx.notify();
            });
        }
    }

    pub(super) fn end_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.working.new = None;
        self.focus_canvas(window, cx);
        cx.notify();
    }

    pub(super) fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Work here".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                let _ = this.update(cx, |s, _| s.working.unsent = None);
                return;
            };
            let Some(folder) = paths.pop() else { return };
            let _ = this.update(cx, |s, cx| {
                s.working.folder = Some(folder.clone());
                s.works_for(Some(folder), cx);
                // It was sent already and only wanted to know where.
                if s.working.new.is_some()
                    && let Some((words, given)) = s.working.unsent.take()
                {
                    s.start_said(words, given, false, cx);
                    s.working.sent = true;
                }
            });
        })
        .detach();
    }

    /// Starts it with the words in the field.
    pub(super) fn start_said(
        &mut self,
        words: String,
        given: Vec<Given>,
        beside: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(new) = self.working.new.clone() else {
            return;
        };
        if new.folder.is_none() && new.fresh {
            self.start_fresh(words, given, cx);
            return;
        }
        let Some(folder) = new.folder.clone() else {
            self.working.unsent = Some((words, given));
            self.pick_folder(cx);
            return;
        };
        let begins = self.begins_as(&new);
        // What was said for another folder may not hold in this one.
        let modes = new.modes();
        let mode = new.mode.filter(|m| modes.contains(m));
        self.working.folder = Some(folder.clone());
        self.working.new = None;
        let first = self
            .works_in(&folder, cx)
            .filter(|_| !beside && new.place == Some(agent::Place::Folder));
        let start = Starting {
            place: new.place,
            provider: new.provider,
            folder,
            launch: agent::Launch::New { prompt: None },
            model: None,
            effort: None,
            mode,
            begins,
            words,
            given,
            instead: None,
            at: new.at.map(|at| at.origin),
        };
        match first {
            Some((card, ..)) => self.hold_start(start, card, cx),
            None => self.launch_session(start, cx),
        }
    }

    /// Something new begins in a folder of its own.
    fn start_fresh(&mut self, words: String, given: Vec<Given>, cx: &mut Context<Self>) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        let named = match words.trim().is_empty() {
            true => super::given::title(&words, &given, |_| false).0,
            false => words.clone(),
        };
        self.working.starting = true;
        cx.spawn(async move |this, cx| {
            let made = outside.new_folder(&named).await;
            let _ = this.update(cx, |s, cx| {
                s.working.starting = false;
                match made {
                    Ok(folder) => {
                        s.works_for(Some(folder), cx);
                        s.start_said(words, given, true, cx);
                    }
                    Err(_) => {
                        s.working.unsent = Some((words, given));
                        s.working.again = true;
                        s.notice("No new folder could be made. Choose one instead.", cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Lets another one look over what this one did, in the same folder.
    pub(super) fn second_look(
        &mut self,
        card: CardId,
        by: agent::Provider,
        cx: &mut Context<Self>,
    ) {
        let live = self.working.live.get(&card);
        let Some((folder, place)) = live.and_then(|l| Some((l.folder.clone()?, l.place))) else {
            return;
        };
        let apart = place == agent::Place::OwnCopy;
        let layer = self.session_layer.read(cx);
        let Some(work) = layer.work(card) else { return };
        let files = work.files();
        let names: Vec<_> = files.iter().map(|f| format!("- {}", f.path)).collect();
        let words = format!(
            "Look over what {} did here: {}. Say what is wrong or missing, and change nothing yet.\n\n{}",
            work.who,
            work.title,
            names.join("\n")
        );
        let at = layer.bounds(card);
        let at = at.map(|r| Point::new(r.origin.x, r.end().y + 96.));
        self.launch_session(
            Starting {
                place: Some(agent::Place::Folder),
                provider: by,
                folder,
                launch: agent::Launch::New { prompt: None },
                model: None,
                effort: None,
                // It looks into the copy of another one, which stays as it is.
                mode: apart.then(|| agent::ModeId("read_only".into())),
                begins: None,
                words,
                given: vec![],
                instead: None,
                at,
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_leads_to_the_folder_of_its_repository() {
        let issue = "https://github.com/Sindresorhus/slugify/issues/80";
        let of = repository(issue).unwrap_or_default();
        assert_eq!(of, "sindresorhus/slugify");
        for other in ["https://github.com/pricing", "https://example.com/a/b"] {
            assert_eq!(repository(other), None);
        }
        let Ok(dir) = tempfile::tempdir() else { return };
        let folder = |name: &str, remote: Option<&str>| {
            let folder = dir.path().join(name);
            let _ = std::fs::create_dir_all(folder.join(".git"));
            if let Some(remote) = remote {
                let says = format!("[remote \"origin\"]\n\turl = {remote}\n");
                let _ = std::fs::write(folder.join(".git/config"), says);
            }
            folder
        };
        assert!(keeps(&folder("slugify", None), &of));
        let mine = "git@github.com:sindresorhus/slugify.git";
        assert!(keeps(&folder("slugs", Some(mine)), &of));
        let more = "https://github.com/sindresorhus/slugify-cli";
        assert!(!keeps(&folder("slugify", Some(more)), &of));
    }
}
