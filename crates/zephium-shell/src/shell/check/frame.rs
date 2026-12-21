//! Exercise the real menus and panels at both ends of the window layout.
use super::*;
use gpui::{point, px, size, ElementId, Pixels, Size};
use places::{Panel, SettingsGroup};
use zephium_ui::{
    parts::flyouts,
    tokens::{size, space},
};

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

    pub(super) async fn menu_button(
        &mut self,
        id: impl Into<ElementId>,
    ) -> Result<Option<gpui::Point<Pixels>>> {
        self.update(|s, w, cx| {
            s.menu_target = Some((id.into(), Target::default()));
            w.refresh();
            cx.notify();
        })?;
        self.within_seconds("menu button painted", 2, |s| {
            s.menu_target
                .as_ref()
                .is_some_and(|(_, at)| at.get().is_some())
        })
        .await?;
        self.update(|s, w, _| {
            let at = s.menu_target.take()?.1.get()?;
            gpui::Bounds::new(gpui::Point::default(), w.viewport_size())
                .contains(&at)
                .then_some(at)
        })
    }

    async fn menu_photo(
        &mut self,
        id: impl Into<ElementId>,
        name: &str,
        width: &str,
    ) -> Result<()> {
        let Some(at) = self.menu_button(id).await? else {
            record(&format!("{name} trigger {width}"), false);
            return Ok(());
        };
        self.open_photo(at, name, width).await
    }

    pub(super) fn focused_flyout(&mut self) -> Result<bool> {
        self.update(|_, w, _| w.context_stack().iter().any(|c| c.contains("Flyout")))
    }

    // A previous menu can finish fading during the click, leaving the
    // total unchanged. Look for a new painted rectangle in this viewport.
    fn menu_panels(&mut self) -> Result<Vec<gpui::Bounds<Pixels>>> {
        self.update(|_, w, _| {
            let viewport = gpui::Bounds::new(gpui::Point::default(), w.viewport_size());
            flyouts()
                .into_iter()
                .filter(|b| !b.intersect(&viewport).is_empty())
                .collect()
        })
    }

    async fn open_photo(&mut self, at: gpui::Point<Pixels>, name: &str, width: &str) -> Result<()> {
        let before = self.menu_panels()?;
        self.click(at).await?;
        self.picture(&format!("frame-{name}-{width}"), None).await?;
        let panels = self.menu_panels()?;
        let focused = self.focused_flyout()?;
        record(
            &format!("{name} menu {width}"),
            focused && panels.iter().any(|b| !before.contains(b)),
        );
        if !focused {
            return Ok(());
        }
        if name == "tools" {
            // Recently closed and Customize toolbar each add a second painted panel.
            for (name, keys) in [
                ("closed", &["home", "down", "down", "right"][..]),
                ("pins", &["end", "right"][..]),
            ] {
                for key in keys {
                    self.key(key)?;
                }
                self.picture(&format!("frame-{name}-{width}"), None).await?;
                record(
                    &format!("{name} menu {width}"),
                    self.focused_flyout()?
                        && self.menu_panels()?.iter().any(|b| !panels.contains(b)),
                );
                self.key("left")?;
                self.pause(180).await;
            }
        }
        self.key("escape")?;
        self.pause(180).await;
        record(&format!("{name} closed {width}"), !self.focused_flyout()?);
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
            self.show_sidebar().await?;
            let run = self.update(|s, w, cx| {
                let model = s.sidebar_model(w, cx);
                let key = model
                    .rows
                    .iter()
                    .flat_map(|row| &row.inside)
                    .find(|row| row.kind == "agent" && row.arrow == Some(false))?
                    .key;
                s.fold_row(key, cx);
                Some(key)
            })?;
            let expanded = self.update(|s, w, cx| {
                let model = s.sidebar_model(w, cx);
                run.and_then(|key| model.row(key)).is_some_and(|row| {
                    row.arrow == Some(true)
                        && row.inside.len() >= 2
                        && row.inside.iter().all(|page| page.kind == "page")
                })
            })?;
            record(&format!("run opens its pages {width}"), expanded);
            self.picture(&format!("frame-run-pages-{width}"), None)
                .await?;
            self.update(|s, _, cx| {
                if let Some(run) = run {
                    s.fold_row(run, cx);
                }
                s.side.floating = false;
            })?;
            self.update(|s, _, cx| s.show_panel(Some(Panel::Agent), cx))?;
            self.picture(&format!("frame-answer-{width}"), None).await?;
            self.update(|s, w, cx| {
                s.show_panel(None, cx);
                s.return_focus(w, cx);
            })?;
        }
        self.resize_frame(old).await
    }

    async fn show_sidebar(&mut self) -> Result<()> {
        // Escape can dismiss the floating sidebar along with its menu.
        if self.update(|s, _, cx| {
            if s.sidebar.target() != 0. || s.side.floating {
                return false;
            }
            s.side.floating = true;
            gpui::App::notify(cx, s.side.layer.entity_id());
            cx.notify();
            true
        })? {
            self.pause(180).await;
        }
        Ok(())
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
            self.show_sidebar().await?;
            // The profile sits just below the window controls. The space name
            // follows the scrolling list, above the variable-height app grid.
            let (profile, space) = self.update(|s, _, _| {
                let list = s.side.list.bounds();
                let profile = point(
                    list.center().x,
                    size::sidebar_top() + space::s8() + size::control_l() / 2.,
                );
                let space = point(
                    list.left() + space::s8() * 3.,
                    list.bottom() + space::s4() + size::sidebar_row() / 2.,
                );
                (profile, space)
            })?;
            self.open_photo(profile, "profile", width).await?;
            self.show_sidebar().await?;
            self.open_photo(space, "space", width).await?;
            self.show_sidebar().await?;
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
            self.pause(180).await;
            self.menu_photo("more-open", "tools", width).await?;
            // Take the resting view after transient feedback has gone.
            if self
                .within_seconds("canvas tools clear", 9, |s| s.notices.quiet())
                .await?
            {
                self.picture(&format!("frame-canvas-{width}"), None).await?;
                self.menu_photo("island-adds", "add", width).await?;
                self.menu_photo("zoom-opens", "zoom", width).await?;
            }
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
                        if self.update(|s, _, cx| {
                            s.agent_input()
                                .is_some_and(|input| input.read(cx).value().is_empty())
                        })? {
                            self.update(|s, w, cx| {
                                s.write_in_place(
                                    "Which of these walks can I reach by train?",
                                    w,
                                    cx,
                                )
                            })?;
                            self.picture(&format!("frame-agent-draft-{width}"), None)
                                .await?;
                            self.update(|s, w, cx| s.write_in_place("", w, cx))?;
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
