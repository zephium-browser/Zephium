//! What agents did and do, in the middle: what goes on as cards, what came of
//! the rest as it looks, and what was only said in lines.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::product::Came;
use zephium_ui::material::{edge_layer, focus_ring, Reach, Relief};
use zephium_ui::parts::tile::{self, Shown, Tile};
use zephium_ui::parts::{Button, ButtonSize, Typed as _};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look};

use super::listed::key;
use super::tasks::{run_state, Line, Stage};
use super::{act, TaskRow, TaskState};
use crate::model::ResourceId;
use crate::shell::creature;
use crate::shell::Shell;

/// So many files, and lines of what was said, have room on a tile.
const FILES: usize = 3;
const SAID: usize = 3;

fn over(task: &TaskRow) -> bool {
    matches!(task.state, TaskState::Done | TaskState::Stopped)
}

/// Where it is done, or what began it where that is nowhere.
pub(super) fn home_of(task: &TaskRow) -> Option<SharedString> {
    let place = task.workspace.as_ref().map(|(_, name)| name.clone());
    let place = place.filter(|name| !name.is_empty());
    place.or_else(|| task.by.clone())
}

/// Whether it left something to look at, not only words.
pub(super) fn leaves(task: &TaskRow) -> bool {
    let came = task.outcome.as_ref();
    over(task) && came.is_some_and(|came| came.pictured || came.came.is_some())
}

/// The files that were changed, or a comparison, as it lies on its tile.
fn sheet(came: &Came, said: SharedString, look: &Look) -> AnyElement {
    let page = div()
        .size_full()
        .rounded(radius::card())
        .bg(look.tone.raised)
        .p(space::s12())
        .flex()
        .flex_col()
        .gap(space::s4())
        .step(text::small())
        .text_color(look.ink.secondary);
    let figures = |added: u32, removed: u32| {
        let part = |sign, n, ink| {
            let said = format!("{sign}{n}");
            (n > 0).then(|| div().text_color(ink).child(said))
        };
        let row = div().flex().flex_none().gap(space::s4()).figures();
        row.children(part("+", added, look.status.good.text))
            .children(part("−", removed, look.status.bad.text))
    };
    let line = |name: String, figures: gpui::Div| {
        let name = div().flex_1().min_w_0().one_line().child(name);
        div().flex().gap(space::s8()).child(name).child(figures)
    };
    match came {
        Came::Files {
            first,
            all,
            added,
            removed,
        } => {
            // The sum takes the place of the last where not all have room.
            let shown = first.len().min(FILES);
            let more = *all as usize > shown;
            let files = first[..shown - usize::from(more)].iter();
            let files =
                files.map(|file| line(file.name.clone(), figures(file.added, file.removed)));
            let all = more.then(|| {
                line(format!("{all} files in all"), figures(*added, *removed))
                    .text_color(look.ink.tertiary)
            });
            // What it says of it, and at the foot what it did.
            let said = div()
                .flex_1()
                .min_h_0()
                .step(text::label())
                .text_color(look.ink.primary)
                .child(div().lines(SAID).child(said));
            page.child(said)
                .children(files)
                .children(all)
                .into_any_element()
        }
        Came::Table { head, rows } => {
            let row = |cells: &[String], first, others| {
                let cells = cells.iter().enumerate().map(|(n, cell)| {
                    let cell = div().min_w_0().one_line().child(cell.clone());
                    match n {
                        0 => cell
                            .flex_grow(1.4)
                            .flex_basis(Pixels::ZERO)
                            .text_color(first),
                        _ => cell
                            .flex_grow(1.)
                            .flex_basis(Pixels::ZERO)
                            .text_color(others),
                    }
                });
                div().flex().gap(space::s8()).children(cells)
            };
            let quiet = look.ink.tertiary;
            let rows = rows.iter();
            let rows = rows.map(|cells| row(cells, look.ink.primary, look.ink.secondary));
            page.child(row(head, quiet, quiet))
                .children(rows)
                .into_any_element()
        }
    }
}

impl Shell {
    /// Puts beside each other what has room there: two that go on, or as many
    /// that are over as there are pictures in a line.
    pub(super) fn lay_runs(&mut self, across: usize) {
        self.places.runs.across = across;
        if across < 2 {
            return self.places.runs.arrange(Vec::new());
        }
        let lines = self.task_lines();
        let mut grid: Vec<usize> = (0..lines.len()).collect();
        let (mut first, mut used) = (0, 0);
        for (n, line) in lines.iter().enumerate() {
            let Line::Task(task) = line else {
                used = 0;
                continue;
            };
            let most = match (over(task), leaves(task)) {
                (true, false) => 1,
                (true, true) => across,
                _ => across.div_ceil(2),
            };
            // What was only said begins a line of its own.
            if used > 0 && over(task) && !leaves(task) {
                used = most;
            }
            if used == 0 || used == most {
                (first, used) = (n, 0);
            }
            used += 1;
            grid[n] = first;
        }
        let keys = lines.iter().map(|line| match line {
            Line::Head(stage, _) => key(stage.name()),
            Line::Task(task) => key((task.id.bytes(), over(task), leaves(task))),
        });
        let keys = keys.collect();
        self.places.runs.lay(keys);
        self.places.runs.arrange(grid);
    }

    pub(super) fn runs_wall(&mut self, wide: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let lines = std::rc::Rc::new(self.task_lines());
        let (across, tile) = tile::across(wide);
        let list = self.places.runs.list.clone();
        let row = cx.processor(move |s: &mut Self, n: usize, w: &mut Window, cx| {
            if s.places.runs.drawn_by(n) != n {
                return div().into_any_element();
            }
            let row = s.runs_row(&lines, n, (wide, tile, across), w, cx);
            let row = div().w(wide).flex_none().child(row);
            div()
                .w_full()
                .flex()
                .justify_center()
                .child(row)
                .into_any_element()
        });
        gpui::list(list, row).size_full().into_any_element()
    }

    fn runs_row(
        &mut self,
        lines: &[Line],
        n: usize,
        (wide, tile, across): (Pixels, Pixels, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let tasks = self.places.runs.beside(n).filter_map(|n| lines.get(n));
        let tasks: Vec<TaskRow> = tasks
            .filter_map(|line| match line {
                Line::Task(task) => Some((**task).clone()),
                Line::Head(..) => None,
            })
            .collect();
        match lines.get(n) {
            Some(Line::Head(stage, _)) => {
                let name = match stage {
                    Stage::Done => "What came of it",
                    stage => stage.name(),
                };
                tile::head(self.tr(name), &look).into_any_element()
            }
            Some(Line::Task(task)) if over(task) && !leaves(task) => {
                let task = (**task).clone();
                self.task_row(&task, self.today(), window, cx)
            }
            Some(Line::Task(task)) if over(task) => {
                let tiles: Vec<_> = tasks
                    .iter()
                    .map(|task| self.run_tile(task, tile, window, cx))
                    .collect();
                tile::line(tile, 1).children(tiles).into_any_element()
            }
            _ => {
                let most = across.div_ceil(2) as f32;
                let gap = space::s16();
                let wide = (wide - gap * (most - 1.)) / most;
                let cards: Vec<_> = tasks
                    .iter()
                    .map(|task| self.work_card(task, wide, window, cx))
                    .collect();
                let row = div().flex().gap(gap).pb(space::s12());
                row.children(cards).into_any_element()
            }
        }
    }

    fn run_here(&self, id: ResourceId, window: &Window, cx: &Context<Self>) -> (bool, bool) {
        let hand = &self.places.hands.tasks;
        let focus = hand.focus.as_ref();
        let here = hand.cursor == Some(id) && focus.is_some_and(|f| f.contains_focused(window, cx));
        (here, here && window.last_input_was_keyboard())
    }

    /// What goes on: who does it, what it is, and what is asked or done now.
    fn work_card(
        &mut self,
        task: &TaskRow,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = task.id;
        let (_, ring) = self.run_here(id, window, cx);
        // The head says already that it waits or rests.
        let said = self.say_row(task);
        let plain = said == "Paused" || said == "Needs your answer";
        let said = if plain { "".into() } else { said };
        let ink = match task.state {
            TaskState::Waiting => look.status.wait.text,
            TaskState::Failed => look.status.bad.text,
            _ => look.ink.secondary,
        };
        let home = home_of(task);
        let round = radius::card();
        let answer = (task.state == TaskState::Waiting).then(|| {
            Button::new(("answer-run", key(id.bytes()) as usize), "Answer")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, w, cx| s.open_row(id, w, cx)))
        });
        let mark = self.run_mark(id, run_state(task.state), size::control_m(), &look);
        div()
            .id(("run-card", key(id.bytes()) as usize))
            .role(gpui::Role::ListItem)
            .aria_label(format!("{}, {}", task.title, self.say_row(task)))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .w(wide)
            .px(space::s16())
            .py(space::s12())
            .rounded(round)
            .bg(look.tone.raised)
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet_hover))
            .child(div().flex_none().child(mark))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s2())
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(task.title.clone()),
                    )
                    .when(!said.is_empty(), |el| {
                        let said = div().one_line().step(text::small()).child(said);
                        el.child(said.text_color(ink))
                    })
                    .children(home.map(|home| {
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(home)
                    })),
            )
            .children(answer)
            .child(edge_layer(round, look.edge(Relief::Level, Reach::Panel)))
            .when(ring, |el| el.child(focus_ring(round, &look)))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.places.hands.tasks.cursor = Some(id);
                s.open_row(id, w, cx);
            }))
            .into_any_element()
    }

    /// What is over, as the thing that came of it.
    fn run_tile(
        &mut self,
        task: &TaskRow,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = task.id;
        let (here, ring) = self.run_here(id, window, cx);
        let picture = self.result_picture(id, cx);
        let outcome = task.outcome.as_ref();
        let stands = match outcome.and_then(|came| came.came.as_ref()) {
            Some(came) => {
                let said = outcome.map(|outcome| outcome.line.clone());
                sheet(came, said.unwrap_or_default(), &look)
            }
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(creature::works(run_state(task.state), size::control_l()))
                .into_any_element(),
        };
        let home = home_of(task);
        let stopped = (task.state == TaskState::Stopped).then(|| "Stopped".into());
        let when = stopped.or_else(|| outcome.and_then(|came| came.when.clone()));
        let under = [when, home]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty());
        let under: Vec<String> = under.map(|part| part.to_string()).collect();
        let shown = Shown {
            picture,
            icon: None,
            name: task.title.clone(),
        };
        let of = key(id.bytes()) as usize;
        let tile = Tile::new(
            ("run-tile", of),
            wide,
            shown,
            task.title.clone(),
            under.join(", "),
        );
        tile.face(stands)
            .fresh(task.fresh)
            .cursor(here, ring)
            .on_press(act(cx, move |s, w, cx| {
                s.places.hands.tasks.cursor = Some(id);
                s.open_row(id, w, cx);
            }))
            .into_any_element()
    }

    /// One further or back, in the order they are read.
    pub(super) fn step_run(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.runs_across().concat();
        let cursor = self.places.hands.tasks.cursor;
        let now = rows.iter().position(|(_, id)| Some(*id) == cursor);
        let next = now.map_or(0, |now| now.saturating_add_signed(by));
        if let Some(to) = rows.get(next.min(rows.len().saturating_sub(1))) {
            self.go_to_run(*to, cx);
        }
    }

    /// To the one above or below. False where nothing is above.
    pub(super) fn move_over_wall(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let rows = self.runs_across();
        let cursor = self.places.hands.tasks.cursor;
        let mut found = rows
            .iter()
            .enumerate()
            .filter_map(|(n, row)| Some((n, row.iter().position(|(_, id)| Some(*id) == cursor)?)));
        let next = match found.next() {
            Some((row, column)) => row.checked_add_signed(step).map(|row| (row, column)),
            None => (step > 0).then_some((0, 0)),
        };
        let Some((row, column)) = next else {
            self.places.hands.tasks.cursor = None;
            return false;
        };
        let to = rows.get(row).and_then(|row| row.get(column).or(row.last()));
        if let Some(to) = to {
            self.go_to_run(*to, cx);
        }
        true
    }

    fn go_to_run(&mut self, (line, id): (usize, ResourceId), cx: &mut Context<Self>) {
        self.places.hands.tasks.cursor = Some(id);
        // The head of the first comes into sight with it.
        let line = match line {
            0..=1 => 0,
            line => self.places.runs.drawn_by(line),
        };
        self.places.runs.list.scroll_to_reveal_item(line);
        cx.notify();
    }

    fn runs_across(&self) -> Vec<Vec<(usize, ResourceId)>> {
        let mut rows: Vec<Vec<(usize, ResourceId)>> = Vec::new();
        for (n, line) in self.task_lines().iter().enumerate() {
            let Line::Task(task) = line else { continue };
            match rows.last_mut() {
                Some(row) if row[0].0 == self.places.runs.drawn_by(n) => row.push((n, task.id)),
                _ => rows.push(vec![(n, task.id)]),
            }
        }
        rows
    }
}
