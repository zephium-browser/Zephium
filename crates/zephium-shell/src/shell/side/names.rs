//! What workspaces are called, and calling them something else.

use gpui::{
    div, AnyElement, AppContext as _, Context, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, Styled, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use zephium_ui::tokens::text;

use zephium_host::contract::WorkspaceRow;

use super::{Renaming, UNNAMED};
use crate::model::{self as m, Intent, WorkspaceId};
use crate::shell::Shell;

/// What a page without a title is kept as.
pub(in crate::shell) const NO_TITLE: &str = "Untitled";

pub(in crate::shell) fn chosen(name: &str) -> Option<&str> {
    (!name.trim().is_empty()).then_some(name.trim())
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
        let name = ws.name.clone();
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
        self.start_rename(
            Renaming::Space(self.store.state.places.space),
            name,
            window,
            cx,
        );
    }

    pub(in crate::shell) fn rename_item(
        &mut self,
        id: m::CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(work) = self.session_layer.read(cx).work(id) {
            let name = work.title.to_string();
            self.start_rename(Renaming::Item(id), name, window, cx);
        } else if let Some(card) = self.card(id) {
            self.start_rename(Renaming::Item(id), card.title.clone(), window, cx);
        }
    }

    fn start_rename(
        &mut self,
        what: Renaming,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match what {
            Renaming::Item(_) => "Name this card",
            Renaming::Workspace(_) => "Name this workspace",
            Renaming::Space(_) => "Name this space",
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

    pub(in crate::shell) fn commit_rename(&mut self, cx: &mut Context<Self>) {
        if let Some((Renaming::Item(id), input, _)) = &self.side.renaming
            && self.working.knows(*id)
        {
            let (id, name) = (*id, input.read(cx).value().trim().to_string());
            self.side.renaming = None;
            if !name.is_empty() {
                self.name_session(id, name, cx);
            }
            return;
        }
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
                Some(m::Ask::Edit(Intent::RenameWorkspace(name)))
            }
            Renaming::Workspace(_) => None,
            Renaming::Item(id) => self.card(id).map(|_| m::Ask::RenameRow(id, name)),
            Renaming::Space(id) => {
                let mut space = self
                    .store
                    .state
                    .places
                    .spaces
                    .iter()
                    .find(|s| s.id == id)?
                    .clone();
                space.name = name;
                Some(m::Ask::Edit(Intent::SaveSpace(space)))
            }
        }
    }

    pub(in crate::shell) fn name_of(&self, w: &WorkspaceRow) -> SharedString {
        if w.day.is_some() && self.store.link.private {
            return self.tr("Private").into();
        }
        if self.is_day(w.day.is_some()) {
            return self.tr("Today").into();
        }
        if !w.name.is_empty() {
            return w.name.clone().into();
        }
        w.hint.as_deref().unwrap_or(UNNAMED).to_owned().into()
    }

    pub(in crate::shell) fn workspace_names(
        &self,
    ) -> impl Iterator<Item = (&WorkspaceRow, SharedString)> {
        self.store
            .state
            .places
            .active
            .iter()
            .map(|w| (w, self.name_of(w)))
    }

    pub fn save_before_quit(&mut self, cx: &gpui::App) {
        self.save_scroll();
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
                        .line_height(text::body().line)
                        .aria_label(match what {
                            Renaming::Item(_) => "Card name",
                            Renaming::Workspace(_) => "Workspace name",
                            Renaming::Space(_) => "Space name",
                        }),
                )
                .into_any_element()
        })
    }
}
