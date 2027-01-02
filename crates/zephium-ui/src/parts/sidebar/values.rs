//! What the sidebar shows and who hears about it, as plain values.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    point, px, AnyElement, App, ElementId, KeyDownEvent, Pixels, Point, RenderImage, ScrollHandle,
    SharedString, Window,
};

use crate::parts::{AppIcon, Changed, Cover, Handler, Lead, RunState};
use crate::tokens::size;

/// Which row: a workspace, a day before today, something in the one that is
/// open, or what orders the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Workspace(u128),
    /// A day before today, by the workspace it is kept as.
    Day(u128),
    Item(OutlineKey),
    /// What several things of a workspace came from.
    Subject(u128),
    /// The days of a month: the year times a hundred, and the month.
    Month(u32),
    /// Over a part of the list. Nobody stands on it.
    Head(u8),
}

/// Fixed rows and records never share a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutlineKey {
    Record(u128),
    Slot(u8),
}

impl OutlineKey {
    pub(crate) fn element(self, role: &[u8; 4]) -> ElementId {
        match self {
            Self::Record(id) => crate::element_id(role, id),
            Self::Slot(slot) => ElementId::NamedInteger(
                if role == b"fold" {
                    "fold-slot"
                } else {
                    "item-slot"
                }
                .into(),
                slot.into(),
            ),
        }
    }
}

impl RowKey {
    pub(super) fn element(self, role: &[u8; 4]) -> ElementId {
        match self {
            Self::Workspace(id) => (crate::element_id(b"work", id), tag(role)).into(),
            Self::Day(id) => (crate::element_id(b"pday", id), tag(role)).into(),
            Self::Item(key) => (key.element(b"item"), tag(role)).into(),
            Self::Subject(id) => (crate::element_id(b"subj", id), tag(role)).into(),
            Self::Month(n) => (ElementId::from(("month", n)), tag(role)).into(),
            Self::Head(n) => (ElementId::from(("head", u32::from(n))), tag(role)).into(),
        }
    }
    /// What tells its row from every other for the slip under the list.
    pub(super) fn number(self) -> u128 {
        match self {
            Self::Workspace(id) => id,
            Self::Item(OutlineKey::Record(id)) => !id,
            Self::Item(OutlineKey::Slot(slot)) => slot.into(),
            Self::Day(id) | Self::Subject(id) => id.rotate_left(1),
            Self::Month(n) => u128::from(n) << 8,
            Self::Head(n) => u128::from(n) << 64,
        }
    }
}

fn tag(role: &[u8; 4]) -> SharedString {
    String::from_utf8_lossy(role).into_owned().into()
}

#[derive(Clone)]
pub struct SidebarApp {
    pub key: u128,
    pub shortcut: Option<SharedString>,
    pub sound: bool,
    pub name: SharedString,
    pub icon: AppIcon,
    /// It is what the window shows.
    pub selected: bool,
    /// It has an open page, possibly in the background.
    pub open: bool,
    /// Something new in it.
    pub news: bool,
}

/// What came in a place somebody comes back to, in its own words.
#[derive(Clone)]
pub struct Told {
    pub app: usize,
    pub lead: Lead,
    pub words: SharedString,
    pub when: Option<SharedString>,
}

/// A workspace, or a group or a card in one.
#[derive(Clone)]
pub struct SidebarRow {
    pub key: RowKey,
    pub name: SharedString,
    /// The name describes it, like "Empty note", instead of naming it.
    pub described: bool,
    /// What it is, in a word, to tell two of the same name apart.
    pub kind: &'static str,
    /// The address of the page it is, to tell apart two of one name and kind.
    pub address: SharedString,
    pub lead: Lead,
    /// Its picture. With one it is a taller row, and `about` stands under the
    /// name.
    pub cover: Option<Cover>,
    pub indicators: crate::parts::Indicators,
    /// A few quiet words after the name, as many as there is room for.
    pub about: Option<SharedString>,
    /// The marks of what is folded away in it.
    pub marks: Vec<Lead>,
    /// A day, a count or a time.
    pub end: Option<SharedString>,
    /// An agent that works in it, or is it.
    pub run: Option<RunState>,
    /// Who asks there, seen instead of a mark.
    pub asks: Option<Arc<RenderImage>>,
    /// What is open in this window.
    pub chosen: bool,
    /// Part of the canvas selection, independently of navigation.
    pub selected: bool,
    /// Its name stands out from its neighbours.
    pub strong: bool,
    /// Whether what is in it shows. `None` draws no arrow.
    pub arrow: Option<bool>,
    /// It can be dragged to another place in its list.
    pub moves: bool,
    pub inside: Vec<SidebarRow>,
    /// The pages open beside this one, which share its row.
    pub beside: Vec<SidebarRow>,
}

impl SidebarRow {
    pub fn new(key: RowKey, name: impl Into<SharedString>, lead: Lead) -> Self {
        Self {
            key,
            name: name.into(),
            described: false,
            kind: "",
            address: SharedString::default(),
            lead,
            cover: None,
            indicators: Default::default(),
            about: None,
            marks: Vec::new(),
            end: None,
            run: None,
            asks: None,
            chosen: false,
            selected: false,
            strong: false,
            arrow: None,
            moves: false,
            inside: Vec::new(),
            beside: Vec::new(),
        }
    }

    /// What is in it shows: in a workspace while it is the open one, in a
    /// group while its arrow says so.
    pub(super) fn is_open(&self, current: Option<u128>) -> bool {
        match self.key {
            RowKey::Workspace(id) | RowKey::Day(id) => self.arrow.unwrap_or(current == Some(id)),
            _ => self.arrow.unwrap_or(true),
        }
    }

    /// It is where you are, or holds it.
    pub(super) fn leads(&self) -> bool {
        self.chosen || self.inside.iter().any(Self::leads)
    }

    pub(super) fn walk(&self, current: Option<u128>, each: &mut impl FnMut(&Self)) {
        each(self);
        if self.is_open(current) {
            for row in &self.inside {
                row.walk(current, each);
            }
        }
    }

    /// How high it is, in plain rows.
    pub(super) fn high(&self) -> f32 {
        match self.cover {
            Some(_) => crate::parts::row::TALL,
            None => 1.,
        }
    }

    /// The same with everything in it that shows.
    pub(super) fn whole(&self, current: Option<u128>) -> f32 {
        let mut high = 0.;
        self.walk(current, &mut |row| high += row.high());
        high
    }
}

/// Everything the sidebar shows.
#[derive(Clone, Default)]
pub struct SidebarModel {
    /// How wide it is, where that is not as usual.
    pub width: Option<Pixels>,
    pub apps: Vec<SidebarApp>,
    /// They stand under the list, not over it.
    pub apps_last: bool,
    /// What the places they keep have to tell, under them.
    pub told: Vec<Told>,
    pub space: SharedString,
    /// The window keeps nothing, and its sidebar says so.
    pub private: bool,
    pub rows: Vec<SidebarRow>,
    /// The workspace you are in.
    pub current: Option<u128>,
    /// Where the keyboard is, while the sidebar has it.
    pub cursor: Option<RowKey>,
    /// The row whose menu is open.
    pub menu: Option<RowKey>,
    /// The row being renamed; its editor comes with [`Sidebar::editor`].
    pub renaming: Option<RowKey>,
    pub new_keys: Option<SharedString>,
}

impl SidebarModel {
    fn walk(&self, each: &mut impl FnMut(&SidebarRow)) {
        for row in &self.rows {
            row.walk(self.current, each);
        }
    }

    /// Every row that shows, in reading order.
    pub fn keys(&self) -> Vec<RowKey> {
        let mut keys = Vec::new();
        self.walk(&mut |row| {
            if !matches!(row.key, RowKey::Head(_)) {
                keys.push(row.key);
            }
        });
        keys
    }

    pub fn row(&self, key: RowKey) -> Option<&SidebarRow> {
        fn find(rows: &[SidebarRow], key: RowKey) -> Option<&SidebarRow> {
            rows.iter()
                .find_map(|row| (row.key == key).then_some(row).or(find(&row.inside, key)))
        }
        find(&self.rows, key)
    }

    /// The row that `key` lies in.
    pub fn holder(&self, key: RowKey) -> Option<RowKey> {
        fn find(rows: &[SidebarRow], key: RowKey) -> Option<RowKey> {
            rows.iter().find_map(|row| {
                let mine = row.inside.iter().any(|inside| inside.key == key);
                mine.then_some(row.key).or_else(|| find(&row.inside, key))
            })
        }
        find(&self.rows, key)
    }

    /// The row that lies in the window's slip.
    pub fn chosen(&self) -> Option<RowKey> {
        let mut chosen = None;
        self.walk(&mut |row| {
            if row.chosen && chosen.is_none() {
                chosen = Some(row.key);
            }
        });
        chosen
    }

    /// Scrolls `list` until the row of `key` is in sight, away from the edge
    /// rows fade at.
    pub fn reveal(&self, key: RowKey, list: &ScrollHandle) {
        let (mut found, mut at) = (None, 0.);
        self.walk(&mut |row| {
            if row.key == key {
                found = Some((at, row.high()));
            }
            at += row.high();
        });
        let Some((at, tall)) = found else { return };
        let (row, high) = (size::row(), list.bounds().size.height);
        let top = row * at;
        let margin = if high >= row * 4. { row } else { px(0.) };
        let offset = -list.offset().y;
        let to = if top - margin < offset {
            top - margin
        } else if top + row * tall + margin > offset + high {
            top + row * tall + margin - high
        } else {
            return;
        };
        list.set_offset(point(px(0.), -to.max(px(0.))));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    Task(u128),
    App(u128),
    Workspace(u128),
    /// Everything that belongs to one subject.
    Subject(u128),
    Row {
        id: u128,
        page: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Tile(usize),
    Apps,
    Workspace(u128, usize),
    After(u128),
    /// Behind everything of a subject.
    Behind(u128),
    Space(u128),
}

impl Target {
    pub fn accepts(self, from: Carry) -> bool {
        match (from, self) {
            (Carry::Task(_), Self::Workspace(..))
            | (Carry::Row { page: true, .. }, Self::Tile(_) | Self::Apps)
            | (Carry::App(_), Self::Tile(_) | Self::Workspace(..))
            | (Carry::Row { .. } | Carry::Subject(_), Self::Workspace(..) | Self::Space(_))
            | (Carry::Row { .. }, Self::Behind(_))
            | (Carry::Subject(_), Self::After(_)) => true,
            (Carry::Workspace(id), Self::Workspace(other, _))
            | (Carry::Subject(id), Self::Behind(other))
            | (Carry::Row { id, .. }, Self::After(other)) => id != other,
            _ => false,
        }
    }
}

/// A key pressed while the sidebar has the keyboard.
pub type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
/// What a quick look at another workspace shows, made when it opens.
pub type PeekView = Rc<dyn Fn(u128, &mut Window, &mut App) -> AnyElement>;

#[derive(Default, Clone)]
pub struct SidebarActions {
    pub on_app: Option<Changed<usize>>,
    pub on_new_workspace: Option<Handler>,
    /// A row was clicked, with the click count.
    pub on_row: Option<Changed<(RowKey, usize)>>,
    /// A row's arrow was pressed.
    pub on_fold: Option<Changed<RowKey>>,
    pub on_close: Option<Changed<RowKey>>,
    /// A row's menu was asked for, at this point in the window.
    pub on_menu: Option<Changed<(RowKey, Point<Pixels>)>>,
    pub pickup: Option<Changed<(Carry, Point<Pixels>)>>,
    pub targets: DropAreas,
    pub moving: Option<Carry>,
    pub over: Option<Target>,
    pub on_drop: Option<Changed<(Carry, Target)>>,
    pub on_app_menu: Option<Changed<(u128, Point<Pixels>)>>,
    pub on_remove_app: Option<Changed<u128>>,
    /// The middle button asked to close a pinned place's page.
    pub on_app_close: Option<Changed<u128>>,
    pub on_key: Option<KeyHandler>,
    /// A quick look at another workspace, shown while the pointer rests on it.
    pub peek: Option<PeekView>,
    pub page_peek: Option<PeekView>,
    /// The same of a subject.
    pub subject_peek: Option<PeekView>,
    /// The pointer came to a pinned place, or left it.
    pub on_app_hover: Option<Changed<(u128, bool)>>,
    pub warm: bool,
    pub preview_change: Option<Changed<(u128, bool)>>,
}

type HitRegion = (Target, gpui::Bounds<Pixels>);

/// Hit regions from the last layout, shared with the drag crossing the canvas edge.
#[derive(Clone, Default)]
pub struct DropAreas(Rc<std::cell::RefCell<Vec<HitRegion>>>);

impl DropAreas {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    pub fn at(&self, p: Point<Pixels>) -> Option<Target> {
        self.0
            .borrow()
            .iter()
            .rev()
            .find(|(_, b)| b.contains(&p))
            .map(|(target, _)| *target)
    }
    pub fn area(&self, target: Target) -> impl gpui::IntoElement + use<> {
        use gpui::Styled as _;
        let areas = self.clone();
        gpui::canvas(
            move |b, w, _| {
                areas
                    .0
                    .borrow_mut()
                    .push((target, b.intersect(&w.content_mask().bounds)));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

/// Names that tell siblings apart: the name, and its kind where two share it.
/// Where the kind is shared too, the site, or the page's place on it.
pub(crate) fn names<'a>(
    rows: impl Iterator<Item = (&'a str, &'static str, &'a str)>,
) -> Vec<SharedString> {
    let rows: Vec<_> = rows.collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut twins: HashMap<(&str, &str), Vec<&str>> = HashMap::new();
    for (name, kind, address) in &rows {
        *seen.entry(name).or_default() += 1;
        twins.entry((name, kind)).or_default().push(place(address));
    }
    let site = |place: &'a str| place.split('/').next().unwrap_or(place);
    let named = |&(name, kind, address): &(&'a str, &'static str, &'a str)| {
        if seen[name] == 1 {
            return name.to_owned().into();
        }
        let alike = &twins[&(name, kind)];
        let from = place(address);
        let apart = if alike.len() == 1 || from.is_empty() {
            kind
        } else if alike.iter().filter(|a| site(a) == site(from)).count() == 1 {
            site(from)
        } else if alike.iter().filter(|a| **a == from).count() == 1 {
            from
        } else {
            kind
        };
        match apart {
            "" => name.to_owned().into(),
            apart => format!("{name}, {apart}").into(),
        }
    };
    rows.iter().map(named).collect()
}

/// An address as it may be said: without its scheme, and without what follows
/// the path, which may be long, or theirs.
fn place(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    rest.strip_prefix("www.")
        .unwrap_or(rest)
        .trim_end_matches('/')
}

/// A shortcut in the platform's words: "⌘\\" or "Ctrl \\".
pub fn keys(key: &str) -> SharedString {
    if cfg!(target_os = "macos") {
        format!("⌘{key}").into()
    } else {
        format!("Ctrl {key}").into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign::Sign;

    #[test]
    fn sibling_names_are_told_apart_only_where_they_collide() {
        let got = names(
            [
                ("Lisbon", "page", ""),
                ("Notes", "note", ""),
                ("Notes", "page", ""),
                ("Draft", "note", ""),
                ("Draft", "note", ""),
                ("Map", "page", "https://www.coast.example/walks"),
                ("Map", "page", "https://hills.example/walks"),
                ("Log", "page", "https://coast.example/one?from=me"),
                ("Log", "page", "https://coast.example/two"),
            ]
            .into_iter(),
        );
        assert_eq!(
            got,
            [
                "Lisbon",
                "Notes, note",
                "Notes, page",
                "Draft, note",
                "Draft, note",
                "Map, coast.example",
                "Map, hills.example",
                "Log, coast.example/one",
                "Log, coast.example/two",
            ]
        );
    }

    fn row(key: RowKey, inside: Vec<SidebarRow>, arrow: Option<bool>) -> SidebarRow {
        SidebarRow {
            inside,
            arrow,
            ..SidebarRow::new(key, "row", Lead::Sign(Sign::Canvas))
        }
    }

    #[test]
    fn the_keyboard_walks_only_rows_that_show() {
        let card = |id| RowKey::Item(OutlineKey::Record(id));
        let group = |open| row(card(2), vec![row(card(3), vec![], None)], Some(open));
        let mut model = SidebarModel {
            rows: vec![
                row(RowKey::Workspace(1), vec![group(true)], None),
                row(RowKey::Workspace(9), vec![row(card(8), vec![], None)], None),
            ],
            current: Some(1),
            ..SidebarModel::default()
        };
        let (one, nine) = (RowKey::Workspace(1), RowKey::Workspace(9));
        assert_eq!(model.keys(), [one, card(2), card(3), nine]);
        model.rows[0].inside = vec![group(false)];
        assert_eq!(model.keys(), [one, card(2), nine]);
        model.current = Some(9);
        assert_eq!(model.keys(), [one, nine, card(8)]);
        assert!(model.row(card(3)).is_some());
    }
}
