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

    pub(in crate::shell) fn fold_row(&mut self, key: RowKey, cx: &mut Context<Self>) {
        let Some(id) = self.workspace() else { return };
        if key == workspace_key(id) {
            self.side.cursor = Some(key);
            self.choose(id, |c| c.closed = !c.closed, cx);
        } else if let RowKey::Item(OutlineKey::Record(_)) = key {
            self.side.cursor = Some(key);
            self.side.expanded_run = (self.side.expanded_run != Some(key)).then_some(key);
            gpui::App::notify(cx, self.side.layer.entity_id());
            cx.notify();
        } else if key == MORE {
            self.side.cursor = if self.side.outline.choice(id).all {
                Some(MORE)
            } else {
                self.store
                    .state
                    .canvas
                    .outline
                    .get(SHORT)
                    .copied()
                    .map(card_key)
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

    pub(super) fn more_label(&self, id: WorkspaceId) -> Option<String> {
        let len = self.store.state.canvas.outline.len();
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
        let outline = &self.store.state.canvas.outline;
        if outline.is_empty() {
            return;
        }
        let open = !choice.closed;
        row.arrow = Some(open);
        if outline.len() <= SHORT {
            row.inside = self.outline_rows(outline);
            return;
        }
        if choice.all {
            row.inside = self.outline_rows(outline);
        } else {
            // Choose by recency, then keep the person's manual order.
            let mut ids = Vec::with_capacity(SHORT);
            let first = self.place.card();
            let second = self.front.beside.as_ref().map(|b| b.card);
            let opener = active.and_then(|id| match self.card(id)?.origin {
                m::Origin::Card(parent) => Some(parent),
                _ => None,
            });
            for &key in active
                .iter()
                .chain(first.iter())
                .chain(second.iter())
                .chain(opener.iter())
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
            row.inside = self.outline_rows(&ids);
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

    pub(super) fn workspace_lead(&self, w: &WorkspaceRow) -> Lead {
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
        icon.or(current).map_or(
            Lead::Sign(if w.site.is_some() {
                Sign::Page
            } else {
                Sign::Folder
            }),
            Lead::Picture,
        )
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
                    let opened = w
                        .opened_ms
                        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()));
                    let date = opened
                        .as_ref()
                        .and_then(|t| short_day(&t.date().to_string()));
                    let time = opened.map(|t| t.strftime("%H:%M:%S").to_string());
                    (w.site.clone(), date, time)
                })
                .collect();
            for (at, &i) in group.iter().enumerate() {
                let (site, date, time) = &details[at];
                let detail = if site.is_some()
                    && details.iter().filter(|v| v.0 == *site).count() == 1
                {
                    site.as_ref().map(|v| SharedString::from(v.clone()))
                } else if date.is_some() && details.iter().filter(|v| v.1 == *date).count() == 1 {
                    date.clone()
                } else {
                    time.clone()
                        .map(SharedString::from)
                        .or_else(|| site.clone().map(SharedString::from))
                };
                rows[i].end = detail;
            }
        }
    }
}
