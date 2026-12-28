//! Starting an agent: who, where, and the first words.

use std::path::PathBuf;

use zephium_host::cards::outside::protocol as agent;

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
}

/// All that it takes to start one.
pub(super) struct Starting {
    pub place: agent::Place,
    pub provider: agent::Provider,
    pub folder: PathBuf,
    pub launch: agent::Launch,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub words: String,
    pub given: Vec<Given>,
    /// The one this goes on from, and what was said in it.
    pub instead: Option<(Key, Vec<agent::Item>)>,
    pub at: Option<Point>,
}

/// One that is about to be started, while its first words are typed.
#[derive(Clone)]
pub(in crate::shell) struct New {
    pub place: agent::Place,
    pub provider: agent::Provider,
    pub folder: Option<PathBuf>,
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

    /// Opens the field for a new one, with the folder that was last used.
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
        let of = |live: &super::live::Live| live.folder.clone();
        let mine = |live: &&super::live::Live| live.provider == provider;
        let folder = self.working.folder.clone().or_else(|| {
            let live = &self.working.live;
            live.values()
                .filter(mine)
                .find_map(of)
                .or_else(|| live.values().find_map(of))
        });
        let given = self.chosen_things(cx);
        self.keep_draft(cx);
        self.working.chosen = None;
        self.working.new = Some(New {
            provider,
            folder,
            place: agent::Place::Folder,
        });
        self.open_words(window, cx);
        if let Some(field) = &mut self.working.field {
            field.given = given;
        }
        cx.notify();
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
                return;
            };
            let Some(folder) = paths.pop() else { return };
            let _ = this.update(cx, |s, cx| {
                s.working.folder = Some(folder.clone());
                if let Some(new) = &mut s.working.new {
                    new.folder = Some(folder);
                }
                cx.notify();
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
        let Some(folder) = new.folder else {
            self.working.unsent = Some((words, given));
            self.pick_folder(cx);
            return;
        };
        self.working.folder = Some(folder.clone());
        self.working.new = None;
        let first = self
            .works_in(&folder, cx)
            .filter(|_| !beside && new.place == agent::Place::Folder);
        let start = Starting {
            place: new.place,
            provider: new.provider,
            folder,
            launch: agent::Launch::New { prompt: None },
            model: None,
            effort: None,
            words,
            given,
            instead: None,
            at: None,
        };
        match first {
            Some((card, ..)) => self.hold_start(start, card, cx),
            None => self.launch_session(start, cx),
        }
    }

    /// Lets another one look over what this one did, in the same folder.
    pub(super) fn second_look(
        &mut self,
        card: CardId,
        by: agent::Provider,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.working.live.get(&card).and_then(|l| l.folder.clone()) else {
            return;
        };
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
                place: agent::Place::Folder,
                provider: by,
                folder,
                launch: agent::Launch::New { prompt: None },
                model: None,
                effort: None,
                words,
                given: vec![],
                instead: None,
                at,
            },
            cx,
        );
    }
}
