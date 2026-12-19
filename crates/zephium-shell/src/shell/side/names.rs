//! What workspaces are called, and calling them something else.

use gpui::{
    div, AnyElement, AppContext as _, Context, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, Styled, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use zephium_ui::tokens::text;

use zephium_host::contract::WorkspaceRow;

use super::{Renaming, UNNAMED};
use crate::model::{self as m, Intent, Outline as _, WorkspaceId};
use crate::shell::Shell;

/// The longest name borrowed from a page or note.
const LONGEST: usize = 25;
/// What a page without a title is kept as.
pub(in crate::shell) const NO_TITLE: &str = "Untitled";

/// A name a person gave, as opposed to an empty one or one made up for
/// them ("New workspace 3", "Untitled", the address of a page without a title).
pub(in crate::shell) fn chosen(name: &str) -> Option<&str> {
    let name = name.trim();
    let made = name
        .strip_prefix("New workspace")
        .is_some_and(|rest| rest.is_empty() || rest.trim().parse::<u32>().is_ok());
    (!name.is_empty() && !made && name != NO_TITLE && !is_machine(name)).then_some(name)
}

/// The bare address of a computer, like "127.0.0.1:8080".
fn is_machine(name: &str) -> bool {
    let host = name.rsplit_once(':').map_or(name, |(host, port)| {
        if port.parse::<u16>().is_ok() {
            host
        } else {
            name
        }
    });
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok()
}

/// A card's title as a name, when it is one: not empty, not where it is.
pub(super) fn as_name(title: &str, site: Option<&str>) -> Option<String> {
    let title = title.trim();
    let address = title.contains("://")
        || is_machine(title)
        || site.is_some_and(|site| {
            title.get(..site.len()).is_some_and(|head| {
                head.eq_ignore_ascii_case(site)
                    && matches!(title[site.len()..].chars().next(), None | Some(':' | '/'))
            })
        });
    (!title.is_empty() && !address && title != "Note" && title != NO_TITLE)
        .then(|| crate::shell::answer::short(title, LONGEST))
}

impl Shell {
    pub(in crate::shell) fn rename_workspace(
        &mut self,
        w: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.store.state.places.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        // A workspace is renamed from inside it: the store names the one
        // you are in. Elsewhere, go there first and rename on arrival.
        if Some(w) != self.workspace() {
            self.side.rename_on_arrival = Some(w);
            self.switch_workspace(w, window, cx);
            return;
        }
        self.side.rename_on_arrival = None;
        let name = if ws.name.is_empty() {
            self.content_name()
                .map(|(name, _)| name)
                .unwrap_or_default()
        } else {
            ws.name.clone()
        };
        self.start_rename(Renaming::Workspace(w), name, window, cx);
    }

    pub(in crate::shell) fn rename_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .store
            .state
            .places
            .spaces
            .iter()
            .find(|s| s.id == self.store.state.places.space)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.start_rename(Renaming::Space, name, window, cx);
    }

    fn start_rename(
        &mut self,
        what: Renaming,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match what {
            Renaming::Workspace(_) => "Name this workspace",
            Renaming::Space => "Name this space",
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(name)
        });
        let sub = cx.subscribe_in(&input, window, move |this, _, e: &InputEvent, _, cx| {
            if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_rename(cx);
            }
        });
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.side.renaming = Some((what, input, sub));
        cx.notify();
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.take_rename(cx) {
            self.enqueue(ask);
        }
        cx.notify();
    }

    fn take_rename(&mut self, cx: &gpui::App) -> Option<m::Ask> {
        let (what, input, _) = self.side.renaming.take()?;
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return None;
        }
        match what {
            Renaming::Workspace(w) if Some(w) == self.workspace() => {
                // Keep a result arriving before this save from naming it too.
                self.side.named = Some(w);
                Some(m::Ask::Edit(Intent::RenameWorkspace(name)))
            }
            Renaming::Workspace(_) => None,
            Renaming::Space => {
                let mut space = self
                    .store
                    .state
                    .places
                    .spaces
                    .iter()
                    .find(|s| s.id == self.store.state.places.space)?
                    .clone();
                space.name = name;
                Some(m::Ask::Edit(Intent::SaveSpace(space)))
            }
        }
    }

    /// What a workspace is called everywhere: Today, the name it was given, or
    /// the name of what is in it.
    pub(in crate::shell) fn name_of(&self, w: &WorkspaceRow) -> SharedString {
        if self.is_day(w.day.is_some()) {
            return "Today".into();
        }
        if !w.name.is_empty() {
            return w.name.clone().into();
        }
        if Some(w.id) == self.workspace()
            && let Some((name, _)) = self.content_name()
        {
            return name.into();
        }
        UNNAMED.into()
    }

    /// Number empty workspaces in sidebar order, including in the heading.
    pub(in crate::shell) fn workspace_names(
        &self,
    ) -> impl Iterator<Item = (&WorkspaceRow, SharedString)> {
        let mut unnamed = 0;
        self.store.state.places.active.iter().map(move |w| {
            let mut name = self.name_of(w);
            if w.day.is_none() && w.name.is_empty() && name == UNNAMED {
                unnamed += 1;
                if unnamed > 1 {
                    name = format!("{UNNAMED} {unnamed}").into();
                }
            }
            (w, name)
        })
    }

    /// A workspace nobody has named or put anything in, other than this one.
    pub(in crate::shell) fn unused_workspace(&self) -> Option<WorkspaceId> {
        let active = self.store.state.places.active.iter();
        active
            .filter(|w| Some(w.id) != self.workspace())
            .filter(|w| w.day.is_none() && w.name.is_empty())
            .map(|w| w.id)
            // Asks for it the first time; nothing in it is an answer too.
            .find(|w| {
                self.preview(*w);
                matches!(self.store.previews.get(w), Some(None))
            })
    }

    pub fn save_before_quit(&mut self, cx: &gpui::App) {
        if let Some(ask) = self.take_rename(cx) {
            self.enqueue(ask);
        }
        self.save_camera(cx);
    }

    fn rename_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "escape" {
            self.side.renaming = None;
            cx.stop_propagation();
            self.side.focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn editor(&self, what: Renaming, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (w, input, _) = self.side.renaming.as_ref()?;
        (*w == what).then(|| {
            div()
                .capture_key_down(cx.listener(Self::rename_key))
                .child(
                    Input::new(input)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::body().line)
                        .text_size(text::body().size)
                        .aria_label(match what {
                            Renaming::Workspace(_) => "Workspace name",
                            Renaming::Space => "Space name",
                        }),
                )
                .into_any_element()
        })
    }

    /// The first card can name the workspace. A run names it from its
    /// plan, before any of the pages it opened can claim it.
    /// The second value says whether the title is ready to save.
    fn content_name(&self) -> Option<(String, bool)> {
        let canvas = &self.store.state.canvas;
        if self.is_day(canvas.workspace.day.is_some()) {
            return None;
        }
        let board = self.board.borrow();
        canvas.outline().into_iter().find_map(|(_, cards)| {
            let lead = cards.into_iter().find(|c| !self.is_run_card(c))?;
            if matches!(lead.kind, m::CardKind::Search(_)) {
                // The card arrives before its subject. Never commit the
                // provisional query while the search is still being read.
                let ready = self.store.subject(lead.id).is_some();
                // Keep the whole question up to the workspace storage limit.
                let (title, _) = zephium_core::work::context::truncate(&lead.title, 1024);
                return Some((title, ready));
            }
            let face = board.faces.get(&lead.id);
            let site = face.and_then(|face| face.site.as_deref());
            face.and_then(|face| as_name(&face.title, site))
                .or_else(|| as_name(&lead.title, site))
                .map(|name| (name, true))
        })
    }

    /// Gives an unnamed workspace the name of its first card, once.
    pub(super) fn name_from_content(&mut self) {
        let c = &self.store.state.canvas;
        let w = c.workspace.id;
        if c.workspace.day.is_some()
            || !c.workspace.name.is_empty()
            || self.side.renaming.is_some()
            || self.side.named == Some(w)
        {
            return;
        }
        let Some((name, true)) = self.content_name() else {
            return;
        };
        self.side.named = Some(w);
        self.enqueue(m::Ask::Edit(Intent::RenameWorkspace(name)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_not_a_name() {
        assert_eq!(chosen("127.0.0.1:5050"), None);
        assert_eq!(chosen("localhost"), None);
        assert_eq!(chosen("New workspace 3"), None);
        assert_eq!(chosen("Node.js"), Some("Node.js"));
        assert_eq!(as_name("example.com/a", Some("example.com")), None);
        assert_eq!(
            as_name("Wikipedia", Some("wikipedia.org")),
            Some("Wikipedia".into())
        );
        assert_eq!(as_name("Überblick", Some("a.de")), Some("Überblick".into()));
    }
}
