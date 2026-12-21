//! Exercise the real menus and panels at both ends of the window layout.
use super::*;
use gpui::{px, size, ElementId, Entity, Pixels, Size};
use places::{Panel, SettingsGroup};
use zephium_ui::parts::{Flyout, Opens};

const WIDTHS: [(&str, f32, f32); 2] = [("wide", 1280., 820.), ("narrow", 760., 560.)];

impl<H: Capture> Check<'_, H> {
    async fn resize_frame(&mut self, to: Size<Pixels>) -> Result<()> {
        self.update(|_, w, _| w.resize(to))?;
        self.pause(450).await;
        record(
            "window width settled",
            self.update(|_, w, _| {
                (w.viewport_size().width - to.width).abs() < zephium_ui::tokens::space::s2()
            })?,
        );
        Ok(())
    }

    async fn menu_photo(
        &mut self,
        id: impl Into<ElementId>,
        name: &str,
        width: &str,
    ) -> Result<()> {
        let target = self.update(|s, w, cx| {
            let target = Opens::open_for_check(id, cx);
            gpui::App::notify(cx, s.side.layer.entity_id());
            w.refresh();
            cx.notify();
            target
        })?;
        self.pause(300).await;
        let found = target.borrow().clone();
        drop(target);
        let Some(flyout) = found else {
            record(&format!("{name} trigger {width}"), false);
            return Ok(());
        };
        self.popup_photo(&flyout, name, width, false).await?;
        if name == "tools" {
            // Recently closed and Customize toolbar. Exercise keyboard placement, too.
            for (name, keys) in [
                ("closed", &["home", "down", "down", "right"][..]),
                ("pins", &["end", "right"][..]),
            ] {
                for key in keys {
                    self.key(key)?;
                }
                self.popup_photo(&flyout, name, width, true).await?;
                self.key("left")?;
                self.pause(180).await;
            }
        }
        self.update(|_, w, cx| {
            flyout.update(cx, |menu, cx| {
                menu.close(w, cx);
                cx.notify();
            })
        })?;
        self.pause(180).await;
        Ok(())
    }

    async fn popup_photo(
        &mut self,
        flyout: &Entity<Flyout>,
        name: &str,
        width: &str,
        nested: bool,
    ) -> Result<()> {
        self.picture(&format!("frame-{name}-{width}"), None).await?;
        record(
            &format!("{name} menu {width}"),
            self.update(|_, _, cx| flyout.read(cx).shows_menu(nested))?,
        );
        Ok(())
    }

    pub(super) async fn page_frame(&mut self, page: CardId) -> Result<()> {
        let old = self.update(|_, w, _| w.viewport_size())?;
        for (width, x, y) in WIDTHS {
            self.resize_frame(size(px(x), px(y))).await?;
            self.picture(&format!("frame-page-{width}"), Some(page))
                .await?;
            self.menu_photo("page-more-opens", "page-actions", width)
                .await?;
            self.menu_photo(("site-opens", canvas_id(page) as u64), "site", width)
                .await?;
            self.update(|s, w, cx| {
                s.side.floating = s.sidebar.target() == 0.;
                s.open_menu(
                    menu::Subject::Row(side::card_key(page)),
                    gpui::point(s.side_width(), w.viewport_size().height / 2.),
                    w,
                    cx,
                );
            })?;
            self.picture(&format!("frame-tab-menu-{width}"), None)
                .await?;
            self.close_sidebar_menu()?;
            self.update(Shell::open_talk)?;
            self.picture(&format!("frame-page-ask-{width}"), None)
                .await?;
            self.update(Shell::toggle_talk)?;
        }
        self.resize_frame(old).await
    }

    pub(super) async fn split_field(&mut self) -> Result<()> {
        let old = self.update(|_, w, _| w.viewport_size())?;
        for (width, x, y) in WIDTHS {
            self.resize_frame(size(px(x), px(y))).await?;
            self.picture(&format!("frame-split-{width}"), None).await?;
            self.field_photos("split", width).await?;
        }
        self.resize_frame(old).await
    }

    async fn field_photos(&mut self, place: &str, width: &str) -> Result<()> {
        for agent in [false, true] {
            self.update(|s, w, cx| {
                s.new_field(w, cx);
                s.field.agent = Some(agent);
                s.type_in_field("Coastal walks near Lisbon", w, cx);
            })?;
            let mode = if agent { "agent" } else { "search" };
            self.picture(&format!("frame-{place}-{mode}-{width}"), None)
                .await?;
            if place == "field"
                && !agent
                && self.update(|s, _, _| {
                    s.store
                        .state
                        .settings
                        .value
                        .shortcuts()
                        .entries()
                        .iter()
                        .any(|e| e.enabled)
                })?
            {
                self.menu_photo("shortcuts", "search-shortcuts", width)
                    .await?;
            }
            if place == "field" && agent {
                self.menu_photo("choose-model", "field-model", width)
                    .await?;
                self.menu_photo("add-opens", "field-attach", width).await?;
            }
        }
        self.update(|s, w, cx| {
            s.field.clear(w, cx);
            s.field.close(w, cx);
            s.return_focus(w, cx);
            cx.notify();
        })?;
        self.pause(350).await;
        Ok(())
    }

    pub(super) async fn agent_frame(&mut self) -> Result<()> {
        let old = self.update(|_, w, _| w.viewport_size())?;
        for (width, x, y) in WIDTHS {
            self.resize_frame(size(px(x), px(y))).await?;
            self.update(|s, _, cx| s.show_panel(Some(Panel::Agent), cx))?;
            self.picture(&format!("frame-answer-{width}"), None).await?;
            self.update(|s, w, cx| {
                s.show_panel(None, cx);
                s.return_focus(w, cx);
            })?;
        }
        self.resize_frame(old).await
    }

    fn close_sidebar_menu(&mut self) -> Result<()> {
        self.update(|s, w, cx| {
            if let Some(menu) = &s.menu {
                menu.flyout.update(cx, |menu, cx| {
                    menu.close(w, cx);
                    cx.notify();
                });
            }
            s.side.floating = false;
            cx.notify();
        })
    }

    pub(super) async fn frame(&mut self) -> Result<()> {
        let old = self.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.field.close(w, cx);
            s.go_back(w, cx);
            s.focus_canvas(w, cx);
            w.viewport_size()
        })?;
        for (width, x, y) in WIDTHS {
            self.resize_frame(size(px(x), px(y))).await?;
            self.update(|s, _, cx| {
                s.side.floating = s.sidebar.target() == 0.;
                cx.notify();
            })?;
            self.menu_photo("person-opens", "profile", width).await?;
            self.menu_photo("space-opens", "space", width).await?;
            self.update(|s, w, cx| {
                if let Some(id) = s.workspace() {
                    s.open_menu(
                        menu::Subject::Row(side::workspace_key(id)),
                        gpui::point(s.side_width(), w.viewport_size().height / 2.),
                        w,
                        cx,
                    );
                }
            })?;
            self.picture(&format!("frame-workspace-{width}"), None)
                .await?;
            self.close_sidebar_menu()?;
            self.menu_photo("more-open", "tools", width).await?;
            self.menu_photo("island-adds", "add", width).await?;
            self.menu_photo("zoom-opens", "zoom", width).await?;
            self.field_photos("field", width).await?;
            for (panel, name) in [
                (Panel::Tasks, "tasks"),
                (Panel::Time, "time"),
                (Panel::Notes, "notes"),
                (Panel::Bookmarks, "bookmarks"),
                (Panel::History, "history"),
                (Panel::Downloads, "downloads"),
                (Panel::Needs, "notifications"),
                (Panel::Brief, "coding"),
                (Panel::Agent, "conversation"),
                (Panel::Settings, "settings"),
            ] {
                self.update(|s, _, cx| s.show_panel(Some(panel), cx))?;
                self.picture(&format!("frame-{name}-{width}"), None).await?;
                match panel {
                    Panel::Tasks => {
                        self.update(|s, _, cx| s.task_menu(cx))?;
                        self.picture(&format!("frame-task-menu-{width}"), None)
                            .await?;
                        self.update(|s, _, cx| {
                            s.split_tasks(cx);
                        })?;
                        self.picture(&format!("frame-full-tasks-{width}"), None)
                            .await?;
                        self.update(|s, _, cx| s.split_tasks(cx))?;
                    }
                    Panel::Time => {
                        self.menu_photo("time-options", "time-options", width)
                            .await?;
                        self.update(|s, _, cx| s.focus_for_picture(cx))?;
                        self.picture(&format!("frame-focus-{width}"), None).await?;
                        self.menu_photo("goals", "focus-goal", width).await?;
                    }
                    Panel::Notes => {
                        self.menu_photo("note-menu", "note-actions", width).await?;
                        self.update(|s, _, cx| s.split_panel(cx))?;
                        self.picture(&format!("frame-notebook-{width}"), None)
                            .await?;
                        self.update(|s, _, cx| s.split_panel(cx))?;
                    }
                    Panel::History if self.update(|s, _, _| !s.history_rows().is_empty())? => {
                        self.menu_photo("clear-history", "history-period", width)
                            .await?
                    }
                    Panel::Agent => {
                        self.menu_photo("workspace-model", "agent-model", width)
                            .await?;
                        if self.update(|s, _, _| s.attachment_cards().next().is_some())? {
                            self.menu_photo("workspace-add", "agent-attachments", width)
                                .await?;
                        }
                        self.field_photos("beside", width).await?;
                    }
                    Panel::Settings => {
                        self.update(|s, _, cx| s.show_settings(SettingsGroup::Extensions, cx))?;
                        self.picture(&format!("frame-extensions-{width}"), None)
                            .await?;
                    }
                    _ => {}
                }
                self.update(|s, w, cx| {
                    s.show_panel(None, cx);
                    s.return_focus(w, cx);
                })?;
            }
        }
        self.resize_frame(old).await
    }
}
