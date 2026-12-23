use super::*;
use indexmap::IndexMap;
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::SettingChange;

pub(super) const SHORT: usize = 6;
pub(super) const MORE: RowKey = RowKey::Item(OutlineKey::Slot(1));
pub(super) const SYMBOLS: [(&str, Sign); 5] = [
    ("Folder", Sign::Folder),
    ("Book", Sign::Book),
    ("Heart", Sign::Heart),
    ("Place", Sign::Pin),
    ("Bookmark", Sign::Bookmark),
];

#[derive(Default, Clone, Copy)]
struct Choice {
    closed: bool,
    all: bool,
    symbol: usize,
}

#[derive(Default)]
pub(super) struct Outline(IndexMap<u128, Choice>);

impl Outline {
    pub(super) fn load(value: V) -> Self {
        let V::Text(lines) = value else {
            return Self::default();
        };
        Self(
            lines
                .lines()
                .filter_map(|line| {
                    let (key, value) = line.split_once(' ')?;
                    let n = value.parse::<usize>().ok()?;
                    Some((
                        key.parse().ok()?,
                        Choice {
                            closed: n & 1 != 0,
                            all: n & 2 != 0,
                            symbol: n >> 2,
                        },
                    ))
                })
                .collect(),
        )
    }

    fn choice(&self, id: WorkspaceId) -> Choice {
        self.0
            .get(&u128::from_be_bytes(id.bytes()))
            .copied()
            .unwrap_or_default()
    }
}

impl Shell {
    pub(super) fn folded(&self, id: WorkspaceId) -> bool {
        self.side.outline.choice(id).closed
    }
    fn choose(
        &mut self,
        id: WorkspaceId,
        change: impl FnOnce(&mut Choice),
        cx: &mut Context<Self>,
    ) {
        let rows = &mut self.side.outline.0;
        let key = u128::from_be_bytes(id.bytes());
        let mut choice = rows.shift_remove(&key).unwrap_or_default();
        change(&mut choice);
        rows.insert(key, choice);
        if rows.len() > 512 {
            rows.shift_remove_index(0);
        }
        if !self.store.link.private {
            let value = rows
                .iter()
                .map(|(key, c)| {
                    format!(
                        "{key} {}",
                        c.symbol * 4 + usize::from(c.all) * 2 + usize::from(c.closed)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            self.enqueue(m::Ask::Set(SettingChange::Set(
                P::SidebarRows,
                V::Text(value),
            )));
        }
        self.side.revealed.set(None);
        cx.notify();
    }

    pub(super) fn symbol(&mut self, id: WorkspaceId, n: usize, cx: &mut Context<Self>) {
        self.choose(id, |c| c.symbol = n, cx);
    }

    pub(super) fn fold_row(&mut self, key: RowKey, cx: &mut Context<Self>) {
        let Some(id) = self.workspace() else { return };
        if key == workspace_key(id) {
            self.side.cursor = Some(key);
            self.choose(id, |c| c.closed = !c.closed, cx);
        } else if key == MORE {
            self.side.cursor = if self.side.outline.choice(id).all {
                Some(MORE)
            } else {
                self.outlined().get(SHORT).copied().map(card_key)
            };
            self.choose(
                id,
                |c| {
                    c.closed = false;
                    c.all = !c.all
                },
                cx,
            );
        }
    }

    /// What lies in the workspace in front, in its order. A program from
    /// outside is here while it works; what it left stands for itself. An agent
    /// that was put away, or that another went on from, is not here.
    fn outlined(&self) -> std::borrow::Cow<'_, [CardId]> {
        let all = &*self.store.state.canvas.outline;
        let gone = |id: &CardId| {
            self.working.away.contains(id) || self.guest(*id).is_some_and(|guest| guest.is_none())
        };
        match all.iter().any(gone) {
            true => all.iter().filter(|id| !gone(id)).copied().collect(),
            false => all.into(),
        }
    }

    pub(super) fn more_label(&self, id: WorkspaceId) -> Option<String> {
        let len = self.outlined().len();
        (len > SHORT).then(|| {
            if self.side.outline.choice(id).all {
                "Show fewer".to_owned()
            } else {
                format!("{} more", len - SHORT)
            }
        })
    }

    pub(super) fn fill_outline(
        &self,
        row: &mut SidebarRow,
        id: WorkspaceId,
        active: Option<CardId>,
    ) {
        let choice = self.side.outline.choice(id);
        let outline = &*self.outlined();
        if outline.is_empty() {
            return;
        }
        let open = !choice.closed;
        row.arrow = Some(open);
        if outline.len() <= SHORT {
            row.inside = self.outline_rows(outline, &row.name);
            return;
        }
        if choice.all {
            row.inside = self.outline_rows(outline, &row.name);
        } else {
            // Whoever waits for an answer is never folded away. Then choose by
            // recency, and keep the person's manual order.
            let mut ids = Vec::with_capacity(SHORT);
            let waits = outline.iter().filter(|id| self.working.waits(**id));
            let works = outline
                .iter()
                .filter(|id| self.working.chosen == Some(**id));
            for &key in waits
                .chain(works)
                .chain(active.iter())
                .chain(self.recent.iter())
                .chain(outline.iter())
            {
                if !ids.contains(&key) && outline.contains(&key) {
                    ids.push(key);
                }
                if ids.len() == SHORT {
                    break;
                }
            }
            ids.sort_by_key(|key| outline.iter().position(|v| v == key));
            row.inside = self.outline_rows(&ids, &row.name);
        }
        let Some(label) = self.more_label(id) else {
            return;
        };
        let mut more = SidebarRow::new(
            MORE,
            label,
            Lead::Sign(if choice.all { Sign::Up } else { Sign::Down }),
        );
        more.described = true;
        row.inside.push(more);
    }

    pub(super) fn workspace_lead(&self, w: &WorkspaceRow, name: &SharedString) -> Lead {
        let choice = self.side.outline.choice(w.id);
        if let Some((_, sign)) = choice.symbol.checked_sub(1).and_then(|i| SYMBOLS.get(i)) {
            return Lead::Sign(*sign);
        }
        let board = self.board.borrow();
        let icon = w.site.as_deref().and_then(|site| board.site_icon(site));
        let current = (Some(w.id) == self.workspace())
            .then(|| {
                self.store
                    .state
                    .canvas
                    .cards
                    .iter()
                    .find_map(|card| match card.kind {
                        CardKind::Page(_) => {
                            board.icon(card.id, board.faces.get(&card.id)?.site.as_deref())
                        }
                        CardKind::Image(_) | CardKind::Piece(_) => board.media.picture(card.id),
                        _ => None,
                    })
            })
            .flatten();
        icon.or(current)
            .map_or_else(|| Lead::Letter(name.clone()), Lead::Picture)
    }

    pub(super) fn distinguish(&self, rows: &mut [SidebarRow], workspaces: &[WorkspaceRow]) {
        let mut groups: HashMap<SharedString, Vec<usize>> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            groups.entry(row.name.clone()).or_default().push(i);
        }
        for group in groups.values().filter(|v| v.len() > 1) {
            let details: Vec<_> = group
                .iter()
                .map(|&i| {
                    let w = &workspaces[i];
                    let date = w
                        .opened_ms
                        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                        .and_then(|t| {
                            short_day(&t.to_zoned(jiff::tz::TimeZone::system()).date().to_string())
                        });
                    (w.site.clone(), date)
                })
                .collect();
            for (at, &i) in group.iter().enumerate() {
                let (site, date) = &details[at];
                let detail = if site.is_some()
                    && details.iter().filter(|v| v.0 == *site).count() == 1
                {
                    site.as_ref().map(|v| self.board.borrow().site_words(v))
                } else if date.is_some() && details.iter().filter(|v| v.1 == *date).count() == 1 {
                    date.clone()
                } else {
                    Some(format!("{} of {}", at + 1, group.len()).into())
                };
                rows[i].end = detail;
            }
        }
    }
}
