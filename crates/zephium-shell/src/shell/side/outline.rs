use super::*;
use indexmap::IndexMap;
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::SettingChange;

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
                            // The second bit once told a list cut short from
                            // a whole one.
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
                .map(|(key, c)| format!("{key} {}", c.symbol * 4 + usize::from(c.closed)))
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
        }
    }

    pub(super) fn fill_outline(&self, row: &mut SidebarRow, id: WorkspaceId) {
        row.inside = self.outline_rows(&self.store.state.canvas.outline);
        if !row.inside.is_empty() {
            row.arrow = Some(!self.side.outline.choice(id).closed);
        }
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
}

/// Workspaces that are called the same get the name of a page only one of
/// them has, or else the day they were opened. What is the same in both is
/// not counted out.
pub(super) fn distinguish(rows: &mut [SidebarRow], workspaces: &[WorkspaceRow]) {
    let mut groups: HashMap<SharedString, Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        groups.entry(row.name.clone()).or_default().push(i);
    }
    let day = |w: &WorkspaceRow| {
        let opened = jiff::Timestamp::from_millisecond(w.opened_ms?).ok()?;
        let day = opened.to_zoned(jiff::tz::TimeZone::system()).date();
        short_day(&day.to_string())
    };
    for (name, group) in groups.iter().filter(|(_, group)| group.len() > 1) {
        let same = || group.iter().map(|&i| &workspaces[i]);
        for &i in group {
            let w = &workspaces[i];
            let alone = |title: &Arc<str>| {
                **title != **name && same().filter(|w| w.pages.contains(title)).count() == 1
            };
            let page = w.pages.iter().find(|title| alone(title));
            let own_day =
                || day(w).filter(|own| same().filter_map(day).filter(|d| d == own).count() == 1);
            rows[i].end = page.map(|title| title.to_string().into()).or_else(own_day);
        }
    }
}

#[test]
fn workspaces_called_the_same_are_told_apart_by_their_pages_and_never_counted() {
    let day = 86_400_000;
    let workspace = |pages: &[&str], opened_ms: i64| WorkspaceRow {
        site: Some("example.com".into()),
        pages: pages.iter().map(|&page| page.into()).collect(),
        opened_ms: Some(opened_ms),
        hint: None,
        id: WorkspaceId::generate(),
        space: zephium_core::ids::SpaceId::generate(),
        name: "Trip".into(),
        day: None,
        changed: Default::default(),
    };
    let ends = |workspaces: &[WorkspaceRow]| {
        let row = |w: &WorkspaceRow| {
            SidebarRow::new(
                workspace_key(w.id),
                w.name.clone(),
                Lead::Sign(Sign::Folder),
            )
        };
        let mut rows: Vec<_> = workspaces.iter().map(row).collect();
        distinguish(&mut rows, workspaces);
        rows.into_iter().map(|r| r.end).collect::<Vec<_>>()
    };
    let both = [
        workspace(&["Trip", "Trains", "Lisbon"], day * 400),
        workspace(&["Trains", "Porto"], day * 400),
    ];
    assert_eq!(ends(&both), [Some("Lisbon".into()), Some("Porto".into())]);
    // Without a page of its own, the day says it, if it says anything.
    let days = ends(&[
        workspace(&["Trains"], day * 400),
        workspace(&["Trains"], day * 404),
    ]);
    assert!(days.iter().all(Option::is_some) && days[0] != days[1]);
    let same = ends(&[
        workspace(&["Trains"], day * 400),
        workspace(&["Trains"], day * 400),
    ]);
    assert_eq!(same, [None, None]);
    assert_eq!(ends(&both[..1]), [None]);
}
