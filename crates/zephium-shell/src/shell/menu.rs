//! The menu that opens where the pointer was pressed. It is built anew on
//! every frame from what it is about, so it never offers what is gone.

use gpui::{
    AnyElement, AppContext as _, Context, ElementId, Entity, Pixels, Point, SharedString, Window,
};
use zephium_ui::parts::sidebar::RowKey;
use zephium_ui::parts::{menu_at, Flyout, Menu, MenuItem};

use super::places::planner::who::Whose;
use super::tools::Tool;
use super::Shell;
use crate::model::{CardId, WorkspaceId};

/// What the menu is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Subject {
    /// The canvas, or what is chosen on it.
    Canvas,
    /// The page this one is to stand beside.
    Beside(CardId),
    /// A row of the sidebar.
    Row(RowKey),
    App(crate::model::ResourceId),
    /// One pinned to the page bar.
    Extension(zephium_core::ids::ExtensionInstallId),
    Note(crate::model::ResourceId),
    /// All of the notes.
    Notes,
    /// A page of the history.
    Visit(i64),
    /// A bookmark or a folder of them.
    Kept(i64),
    /// A download, by what tells it apart.
    Got(u64),
    /// A saved password, never the secret itself.
    Login(u64),
    /// Something of a task, or of its list.
    Task(super::places::planner::TaskMenu),
    /// Who does a step on the way there.
    Step(usize),
}

/// What a menu stands on. It goes with it, whatever takes it away: a key, a
/// button, another window or an agent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ground {
    workspace: Option<WorkspaceId>,
    whole: Option<super::places::Panel>,
    /// What the card at the left shows, for what lies in it.
    card: Option<Tool>,
    /// The task that is open, for what is asked about it.
    task: Option<crate::model::ResourceId>,
}

/// The menu and what it was opened for last.
pub(super) struct Pointed {
    subject: Subject,
    ground: Ground,
    selected: Vec<CardId>,
    _selection: Option<gpui::Subscription>,
    pub(super) flyout: Entity<Flyout>,
}

// The menu distinguishes one, two, and more. Only the first two cases
// use the identities, for opening one card or a pair.
fn selected(canvas: &zephium_canvas::Canvas) -> impl Iterator<Item = CardId> + '_ {
    canvas
        .selection
        .ids
        .iter()
        .take(3)
        .copied()
        .map(CardId::from)
}

impl Shell {
    pub(super) fn open_menu(
        &mut self,
        subject: Subject,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let flyout = match self.menu.take() {
            Some(menu) => menu.flyout,
            None => {
                let flyout = cx.new(|cx| Flyout::new(cx));
                cx.observe(&flyout, |_, _, cx| cx.notify()).detach();
                flyout
            }
        };
        flyout.update(cx, |flyout, cx| flyout.open_at(at, window, cx));
        let mut cards = Vec::new();
        let selection = (subject == Subject::Canvas).then(|| {
            cards.extend(selected(self.canvas.read(cx)));
            let shell = cx.weak_entity();
            gpui::App::observe(cx, &self.canvas, move |canvas, cx| {
                let Some(shell) = shell.upgrade() else { return };
                let Some(menu) = shell.read(cx).menu.as_ref() else {
                    return;
                };
                if menu.selected.iter().copied().ne(selected(canvas.read(cx))) {
                    shell.update(cx, |shell, cx| {
                        if let Some(menu) = &mut shell.menu {
                            menu.selected.clear();
                            menu.selected.extend(selected(canvas.read(cx)));
                            cx.notify();
                        }
                    });
                }
            })
        });
        self.menu = Some(Pointed {
            subject,
            ground: self.ground(subject),
            flyout,
            selected: cards,
            _selection: selection,
        });
        cx.notify();
    }

    fn ground(&self, subject: Subject) -> Ground {
        // These lie in the middle or at the right, wherever the card is.
        let apart = matches!(
            subject,
            Subject::Canvas | Subject::Beside(_) | Subject::Extension(_) | Subject::Step(_)
        );
        let of_task = matches!(subject, Subject::Task(_));
        Ground {
            workspace: self.workspace(),
            whole: self.places.open,
            card: (!apart && self.card_out()).then_some(self.tools.tool),
            task: self.task_in_view().filter(|_| of_task),
        }
    }

    /// What the open menu is about.
    pub(super) fn menu_subject(&self, cx: &gpui::App) -> Option<Subject> {
        let menu = self.menu.as_ref()?;
        menu.flyout.read(cx).is_open().then_some(menu.subject)
    }

    /// A line of a menu that does something to the shell.
    pub(super) fn item(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let shell = cx.weak_entity();
        MenuItem::new(id, name).on_press(move |window, cx| {
            let _ = shell.update(cx, |this, cx| act(this, window, cx));
        })
    }

    pub(super) fn render_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let (subject, flyout) = (menu.subject, menu.flyout.clone());
        if menu.ground != self.ground(subject) {
            self.menu = None;
            flyout.update(cx, |flyout, cx| flyout.close(window, cx));
            return None;
        }
        let menu = self.menu.as_ref()?;
        let menu: Menu = match subject {
            Subject::Canvas => self.canvas_menu(&menu.selected, cx),
            Subject::Beside(id) => self.beside_menu(id, cx),
            Subject::Row(key) => self.row_menu(key, cx),
            Subject::App(id) => self.app_menu(id, cx),
            Subject::Extension(id) => self.extension_menu(id, cx),
            Subject::Note(id) => self.render_note_menu(id, cx),
            Subject::Notes => self.render_notes_menu(cx),
            Subject::Visit(id) => self.render_visit_menu(id, cx),
            Subject::Kept(id) => self.render_kept_menu(id, cx),
            Subject::Got(id) => self.render_got_menu(id, cx),
            Subject::Login(id) => self.render_login_menu(id, cx),
            Subject::Task(menu) => self.render_task_menu(menu, cx),
            Subject::Step(i) => self
                .on_the_way_now(i)
                .map(|_| self.who_menu(Whose::Way(i), cx)),
        }?;
        let element = menu_at(&flyout, menu, window, cx);
        if element.is_none() {
            self.menu = None;
        }
        element
    }
}
