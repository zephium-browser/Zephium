//! The lines of a table that is still being filled in: each has its place from
//! the first moment, and one that nobody could answer goes quietly at the end.

use zephium_host::cards::runs::Lacking;
use zephium_ui::parts::answer::{Heights, Settling};

use super::*;

/// The lines of each table as they were last drawn.
#[derive(Default)]
pub(in crate::shell::answer) struct Tables {
    of: HashMap<u16, Vec<Line>>,
    heights: Heights,
}

struct Line {
    name: String,
    /// Since when it is there or gone, where the table was there before.
    since: Option<Instant>,
    gone: bool,
}

/// A line to draw: which of the table it is now, unless it is leaving.
pub(super) struct Drawn {
    pub at: Option<usize>,
    pub name: String,
    pub share: f32,
}

impl Line {
    fn moves(&self) -> bool {
        self.since.is_some_and(|at| at.elapsed() < motion::open())
    }

    fn share(&self) -> f32 {
        let part = self.since.map_or(1., eased);
        if self.gone {
            1. - part
        } else {
            part
        }
    }
}

impl Tables {
    /// The lines of this table as they are to be drawn now, those that leave
    /// where they stood.
    pub(super) fn now(&mut self, table: u16, names: &[&str], still: bool) -> Vec<Drawn> {
        let known = self.of.contains_key(&table);
        let before = self.of.remove(&table).unwrap_or_default();
        let now = Instant::now();
        let mut old = before.into_iter().peekable();
        let mut lines: Vec<Line> = Vec::with_capacity(names.len());
        let there = |name: &str| names.contains(&name);
        for name in names {
            // Those that went stand before the next that stayed.
            while let Some(gone) = old.next_if(|line| !there(&line.name)) {
                lines.extend(gone.leaves(now, still));
            }
            let was = old.next_if(|line| line.name == **name && !line.gone);
            lines.push(was.unwrap_or_else(|| Line {
                name: (*name).to_owned(),
                since: (known && !still).then_some(now),
                gone: false,
            }));
        }
        let rest = old.filter(|line| !there(&line.name));
        lines.extend(rest.filter_map(|line| line.leaves(now, still)));
        let mut at = 0..;
        let drawn = lines.iter().map(|line| Drawn {
            at: if line.gone { None } else { at.next() },
            name: line.name.clone(),
            share: line.share(),
        });
        let drawn = drawn.collect();
        self.of.insert(table, lines);
        drawn
    }

    pub(super) fn settling(&self, table: u16, wide: f32, still: bool) -> Settling {
        Settling {
            table: key(("table", table)),
            heights: self.heights.clone(),
            wide,
            still,
        }
    }

    pub(in crate::shell::answer) fn moves(&self) -> bool {
        self.of.values().flatten().any(Line::moves)
    }

    pub(in crate::shell::answer) fn clear(&mut self) {
        self.of.clear();
        self.heights.clear();
    }
}

impl Line {
    /// The same on its way out, until nothing is left of it.
    fn leaves(mut self, now: Instant, still: bool) -> Option<Self> {
        if !self.gone {
            (self.gone, self.since) = (true, Some(now));
        }
        (!still && self.moves()).then_some(self)
    }
}

impl AnswerLayer {
    /// What stands in a place as long as it has no value: that it is still
    /// looked up, or, while the line is being written, only that one comes.
    pub(super) fn due(due: &Lacking, (step, rows): (Step, usize), on: On) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let line = || div().h(s.of(step.line)).flex().items_center();
        let says = match due {
            Lacking::Sought => "Looking it up",
            Lacking::Checked(_) => "Checking",
            Lacking::Written => {
                let bar = |i: usize| {
                    let part = if i + 1 == rows { 0.45 } else { 0.92 };
                    let bar = div().h(s.of(space::s8())).w(gpui::relative(part));
                    line().child(bar.rounded_full().bg(look.fill.quiet))
                };
                let bars = div().w_full().flex().flex_col();
                return bars.children((0..rows).map(bar)).into_any_element();
            }
        };
        line()
            .child(look::words(says, text::body(), 1, look.ink.tertiary, s))
            .into_any_element()
    }
}
