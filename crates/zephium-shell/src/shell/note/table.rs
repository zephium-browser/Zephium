//! A note that is a table and nothing else. It lies on the canvas as one and
//! is written in as one; what is kept of it is the note's text, so that
//! everything that reads and writes notes reads and writes it.

use gpui::{
    div, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, SharedString,
    Size, Styled as _, Subscription, Window,
};
use zephium_core::notes::table::{Alignment, Column, Table as Kept};
use zephium_core::product::MAX_CANVAS_NOTE;
use zephium_ui::parts::inline::{self, InputEvent, InputState, Rope};
use zephium_ui::parts::table::{Table, TableAlign, TableAt, TableColumn, TableData, TableEvent};
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{size, space, text, ActiveLook as _, Near};

use super::{Edited, NoteView, Wants};
use crate::actions::{Redo, Undo};
use crate::shell::typing;

/// What a table is called until somebody names it.
const UNNAMED: &str = "Table";

/// A new one, with nothing in it.
pub(in crate::shell) fn empty() -> String {
    written(UNNAMED, &TableData::default(), String::new())
}

/// What a table holds, for whoever draws it.
pub(in crate::shell) fn data_of(kept: &Kept) -> TableData {
    let columns = kept.columns.iter().map(|column| TableColumn {
        align: match column.align {
            Alignment::None => TableAlign::Auto,
            Alignment::Left => TableAlign::Left,
            Alignment::Center => TableAlign::Center,
            Alignment::Right => TableAlign::Right,
        },
        ..TableColumn::new(column.name.clone())
    });
    TableData {
        columns: columns.collect(),
        rows: kept.rows.clone(),
    }
}

/// Nobody wrote anything in it yet.
pub(super) fn is_blank(kept: &Kept) -> bool {
    let blank = |words: &String| words.trim().is_empty();
    (blank(&kept.title) || kept.title == UNNAMED)
        && kept.columns.iter().all(|column| blank(&column.name))
        && kept.rows.iter().flatten().all(blank)
}

fn written(title: &str, data: &TableData, rest: String) -> String {
    let columns = data.columns.iter().map(|column| Column {
        name: column.name.clone(),
        align: match column.align {
            TableAlign::Auto => Alignment::None,
            TableAlign::Left => Alignment::Left,
            TableAlign::Center => Alignment::Center,
            TableAlign::Right => Alignment::Right,
        },
    });
    let kept = Kept {
        title: title.to_owned(),
        columns: columns.collect(),
        rows: data.rows.clone(),
        rest,
    };
    kept.to_markdown()
}

/// How high the line with its name is at full size.
pub(in crate::shell) fn head() -> Pixels {
    text::heading().line + space::s12() * 2.
}

/// What a table needs at full size to be seen whole.
pub struct Needs {
    pub size: Size<f32>,
    /// What it needed before the last change, where it was seen before.
    pub was: Option<Size<f32>>,
}

/// Where it was pressed while it slept, which is where one goes on.
#[derive(Clone, Copy)]
enum Pressed {
    Name,
    At(Point<Pixels>),
}

pub(super) struct Sheet {
    view: Entity<Table>,
    title: SharedString,
    /// While its name is written.
    naming: Option<(Entity<InputState>, Subscription)>,
    /// All of it as it is kept.
    words: Rope,
    pressed: Option<Pressed>,
    needed: Option<Size<f32>>,
    _told: Subscription,
}

impl Sheet {
    pub fn of(words: &str, cx: &mut Context<NoteView>) -> Option<Self> {
        let kept = Kept::whole(words)?;
        let view = cx.new(|cx| {
            let mut table = Table::new(data_of(&kept), cx);
            table.set_awake(false, cx);
            table
        });
        let told = cx.subscribe(&view, |note, _, event: &TableEvent, cx| match event {
            TableEvent::Changed(_) => note.sheet_changed(cx),
            TableEvent::CutShort => cx.emit(Wants::Say("Not everything fits into one table")),
            TableEvent::Left => {}
        });
        Some(Self {
            view,
            title: kept.title.into(),
            naming: None,
            words: Rope::from_str(words),
            pressed: None,
            needed: None,
            _told: told,
        })
    }

    pub fn words(&self) -> Rope {
        self.words.clone()
    }

    pub fn is_blank(&self) -> bool {
        self.words.len() < 512
            && Kept::whole(&self.words.to_string()).is_some_and(|kept| is_blank(&kept))
    }

    pub fn has_keys(&self, window: &Window, cx: &gpui::App) -> bool {
        let named = self.naming.as_ref();
        self.view.focus_handle(cx).contains_focused(window, cx)
            || named.is_some_and(|(name, _)| name.focus_handle(cx).is_focused(window))
    }

    /// What somebody else wrote comes in under what is being written here.
    pub fn take(&mut self, words: &str, window: &mut Window, cx: &mut Context<NoteView>) -> bool {
        let Some(kept) = Kept::whole(words) else {
            return false;
        };
        self.title = kept.title.clone().into();
        self.words = Rope::from_str(words);
        self.view
            .update(cx, |table, cx| table.set_data(data_of(&kept), window, cx));
        true
    }
}

impl NoteView {
    fn sheet_changed(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.sheet else { return };
        let data = sheet.view.read(cx).data();
        let words = written(&sheet.title, data, String::new());
        if words.len() > MAX_CANVAS_NOTE {
            let full = "This table is too long to be kept. Take something out of it";
            return cx.emit(Wants::Say(full));
        }
        sheet.words = Rope::from_str(&words);
        let words = sheet.words();
        cx.emit(Edited(words));
        cx.notify();
    }

    /// Goes on in it where it was pressed, or where one was before.
    pub(super) fn write_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.sheet else { return };
        let at = match sheet.pressed.take() {
            Some(Pressed::Name) => return self.name_sheet(window, cx),
            Some(Pressed::At(at)) => sheet.view.read(cx).at_point(at),
            None => None,
        };
        let blank = sheet.is_blank();
        sheet.view.update(cx, |table, cx| {
            let first = match blank {
                true => TableAt::name(0),
                false => TableAt::cell(0, 0),
            };
            let at = at.or(table.selected().is_none().then_some(first));
            if let Some(at) = at {
                table.choose(at, at, cx);
            }
            window.focus(&table.focus_handle(cx), cx);
        });
        cx.notify();
    }

    pub(super) fn type_in_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<typing::Lands> {
        self.write_sheet(window, cx);
        let view = self.sheet.as_ref()?.view.clone();
        let field = view.update(cx, |table, cx| table.write_over(window, cx));
        field.map(typing::Lands::Lines)
    }

    fn name_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.sheet else { return };
        let name = sheet.title.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(UNNAMED)
                .default_value(name)
        });
        let heard = cx.subscribe_in(&input, window, |note, _, event: &InputEvent, window, cx| {
            let entered = matches!(event, InputEvent::PressEnter { .. });
            if entered || matches!(event, InputEvent::Blur) {
                note.keep_sheet_name(cx);
            }
            if entered {
                note.write_sheet(window, cx);
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        sheet.naming = Some((input, heard));
        cx.notify();
    }

    fn keep_sheet_name(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.sheet else { return };
        let Some((input, _)) = sheet.naming.take() else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        if sheet.title != name {
            sheet.title = name.into();
            self.sheet_changed(cx);
        }
        cx.notify();
    }

    /// Says how large it has to be, once for every change of it.
    fn measure_sheet(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.sheet else { return };
        let data = sheet.view.read(cx).data();
        let size = needs(data, window);
        if sheet.needed != Some(size) {
            let was = sheet.needed.replace(size);
            // Not while it is drawn.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |_, cx| cx.emit(Needs { size, was }));
            });
        }
    }

    pub(super) fn sheet(
        &mut self,
        near: Near,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let writes = self.writes;
        self.measure_sheet(window, cx);
        let look = cx.look();
        let sheet = self.sheet.as_ref()?;
        sheet.view.update(cx, |table, cx| {
            table.set_awake(writes, cx);
            table.set_scale(near.0, cx);
        });
        let step = near.step(text::heading());
        let name = div()
            .id("table-name")
            .flex()
            .flex_none()
            .items_center()
            .h(near.of(head()))
            .px(near.of(space::s12()))
            .step(step)
            .text_color(match sheet.title.is_empty() {
                true => look.ink.tertiary,
                false => look.ink.primary,
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|note, _: &MouseDownEvent, window, cx| {
                    if note.writes {
                        cx.stop_propagation();
                        window.prevent_default();
                        if note.sheet.as_ref().is_some_and(|s| s.naming.is_none()) {
                            note.name_sheet(window, cx);
                        }
                    } else if let Some(sheet) = &mut note.sheet {
                        sheet.pressed = Some(Pressed::Name);
                    }
                }),
            );
        let name = match &sheet.naming {
            Some((input, _)) => {
                let words = inline::words(input, "Name of this table", step);
                name.child(div().flex_1().min_w_0().child(words))
            }
            None => {
                let words = match sheet.title.is_empty() {
                    true => UNNAMED.into(),
                    false => sheet.title.clone(),
                };
                name.child(div().flex_1().min_w_0().one_line().child(words))
            }
        };
        let table = div()
            .id("table")
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|note, press: &MouseDownEvent, _, _| {
                    let asleep = !note.writes;
                    if let Some(sheet) = note.sheet.as_mut().filter(|_| asleep) {
                        sheet.pressed = Some(Pressed::At(press.position));
                    }
                }),
            )
            .child(sheet.view.clone());
        // The menu of the app says it as well as the keys of the table do.
        let drawn = div()
            .id("note-table")
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|note, _: &Undo, window, cx| {
                if let Some(sheet) = &note.sheet {
                    sheet.view.clone().update(cx, |table, cx| {
                        table.undo(window, cx);
                    });
                }
            }))
            .on_action(cx.listener(|note, _: &Redo, window, cx| {
                if let Some(sheet) = &note.sheet {
                    sheet.view.clone().update(cx, |table, cx| {
                        table.redo(window, cx);
                    });
                }
            }))
            .child(name)
            .child(table);
        Some(drawn.into_any_element())
    }
}

/// How large a table is at full size, with the line that adds a row and the
/// place that adds a column.
fn needs(data: &TableData, window: &Window) -> Size<f32> {
    let wide = zephium_ui::parts::table::column_widths(data, window);
    let wide: f32 = wide.iter().map(|(wide, _)| wide).sum();
    let rows = size::row() * (data.rows.len() + 2) as f32;
    gpui::size(
        (wide + f32::from(size::control_l())).ceil(),
        f32::from(head() + rows + space::s2()).ceil(),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::shell::bench::{run, Bench};

    fn drawn(b: &mut Bench) -> anyhow::Result<()> {
        for _ in 0..4 {
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            b.cx.run_until_parked();
        }
        Ok(())
    }

    fn press(b: &mut Bench, keys: &'static str) -> anyhow::Result<()> {
        for key in keys.split(' ') {
            let key = gpui::Keystroke::parse(key)?;
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
            drawn(b)?;
        }
        Ok(())
    }

    fn laid(b: &mut Bench, text: String) -> anyhow::Result<()> {
        b.cx.update(crate::shell::bind_keys);
        b.update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
        b.update(|s, _, _| s.new_note(text))?;
        b.settle(|_| true, |s| !s.notes.is_empty() && s.focus_note.is_none())?;
        drawn(b)
    }

    fn words(b: &mut Bench) -> anyhow::Result<String> {
        b.update(|s, _, cx| {
            let (note, _) = s.notes.values().next().expect("a note");
            note.read(cx).text().to_string()
        })
    }

    #[test]
    fn an_empty_table_is_written_in_from_its_first_name() -> anyhow::Result<()> {
        run(|b| {
            laid(b, empty())?;
            press(b, "M tab P tab D enter")?;
            let text = words(b)?;
            assert!(text.contains("| M | P | D |"), "{text}");
            // What is kept of it says the same.
            b.settle(|_| true, |s| s.store.state.pending.entries.is_empty())?;
            assert_eq!(words(b)?, text);
            let undo = if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            };
            press(b, undo)?;
            let text = words(b)?;
            assert!(text.contains("| M | P |  |"), "{text}");
            Ok(())
        })
    }

    #[test]
    fn a_table_nothing_was_written_in_goes_again() -> anyhow::Result<()> {
        run(|b| {
            laid(b, empty())?;
            press(b, "escape")?;
            b.settle(|_| true, |s| s.cards().is_empty())?;
            Ok(())
        })
    }

    #[test]
    fn its_card_is_as_large_as_the_table() -> anyhow::Result<()> {
        run(|b| {
            let text = "# Machines\n\n| Name | Price |\n| --- | --- |\n| Mini | $449 |\n";
            laid(b, text.into())?;
            let size = |b: &mut Bench| {
                b.read(|s| {
                    let bounds = s.cards()[0].bounds;
                    (bounds.width, bounds.height)
                })
            };
            let before = size(b);
            press(b, "tab tab N enter")?;
            b.settle(|_| true, |s| s.store.state.pending.entries.is_empty())?;
            drawn(b)?;
            let row = f32::from(size::row()) as u16;
            assert_eq!(size(b).1, before.1 + row, "{before:?} {:?}", words(b)?);
            Ok(())
        })
    }

    #[test]
    fn what_an_agent_fills_in_comes_under_what_is_written() -> anyhow::Result<()> {
        run(|b| {
            laid(b, "| Name | Price |\n| --- | --- |\n| Mini |  |\n".into())?;
            press(b, "x")?;
            let theirs = "| Name | Price |\n| --- | --- |\n| Mini | $449 |\n";
            b.update(|s, w, cx| {
                let (note, _) = s.notes.values().next().expect("a note");
                let note = note.clone();
                assert!(note.update(cx, |note, cx| note.take(theirs, w, cx)));
                assert!(!note.update(cx, |note, cx| note.take("Only words", w, cx)));
            })?;
            press(b, "enter")?;
            let text = words(b)?;
            assert!(text.contains("| x | $449 |"), "{text}");
            Ok(())
        })
    }
}
