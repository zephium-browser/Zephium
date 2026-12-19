//! The menu that opens where the pointer was pressed. It is built anew on
//! every frame from what it is about, so it never offers what is gone.

use gpui::{
    AnyElement, AppContext as _, Context, ElementId, Entity, Pixels, Point, SharedString, Window,
};
use zephium_ui::parts::sidebar::RowKey;
use zephium_ui::parts::{menu_at, Flyout, Menu, MenuItem};

use super::Shell;

/// What the menu is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Subject {
    /// The canvas, or what is chosen on it.
    Canvas,
    /// A row of the sidebar.
    Row(RowKey),
}

/// The menu and what it was opened for last.
pub(super) struct Pointed {
    subject: Subject,
    flyout: Entity<Flyout>,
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
        self.menu = Some(Pointed { subject, flyout });
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            menu.flyout.update(cx, |flyout, cx| {
                flyout.close(window, cx);
                cx.notify();
            });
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
        let menu: Menu = match subject {
            Subject::Canvas => self.canvas_menu(cx),
            Subject::Row(key) => self.row_menu(key, cx),
        }?;
        menu_at(&flyout, menu, window, cx)
    }
}
