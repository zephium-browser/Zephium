//! What was copied: found by its words, by what it is and by where it is
//! from, and put back where the person was. It is read when the launcher opens
//! and gone when it closes; of a long text or a picture only the chosen one is
//! held.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, RenderImage, ScrollHandle, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window,
};
use zephium_core::product::Date;
use zephium_find::copied::{Asked, Piece};
use zephium_find::doing::Doing;
use zephium_find::{Found, Thing, What};
use zephium_host::clipboard::{colour, Content, Entry, Kind, Stand, DAYS};

use super::{today, Asked as Asks, At, Deed, Launcher, Was};
use crate::clips::{kinds, Clips, Just};
use crate::shell::places::words;
use zephium_ui::parts::field::under::Hit;
use zephium_ui::sign::Sign;

/// Among other things, only a few.
const FEW: usize = 3;
/// Words somebody types on purpose, not on the way to something else.
const LETTERS: usize = 3;
/// How wide a picture is held for a row, and for the chosen thing.
const ROW: u32 = 96;
const WHOLE: u32 = crate::clips::SMALL;
/// A text is shown as far as somebody reads it here.
const READ: usize = 12_000;
/// So long the person reads that it was copied.
const SAID: std::time::Duration = std::time::Duration::from_millis(1600);

/// Everything the launcher knows of what was copied.
#[derive(Default)]
pub(super) struct Copied {
    pub all: Arc<[Known]>,
    /// What was copied a moment ago. Its place is held until it was read.
    pub just: Option<Option<u64>>,
    /// The list is about these and nothing else.
    pub level: Option<Level>,
    /// The days that are said before it is turned on.
    pub days: usize,
    pictures: HashMap<(u64, u32), Option<Arc<RenderImage>>>,
    /// Pictures nobody sees any more, until the next one is drawn.
    pub gone: Vec<Arc<RenderImage>>,
    reads: Option<Task<()>>,
    pub list: UniformListScrollHandle,
    /// Where one is in the chosen thing.
    pub reading: ScrollHandle,
}

/// One of them, and its row. Rows are made once, before the list is shown, so
/// that a letter only has to choose among them.
pub(super) struct Known {
    entry: Entry,
    row: Found,
    day: Option<Date>,
}

/// Its name, its sign and what belongs to it.
type Sort = (&'static str, Sign, fn(&Entry) -> bool);
/// The kinds the list can be narrowed to, as they stand in the line.
pub(super) const SORTS: [Sort; 7] = [
    ("Texts", Sign::Answer, |e| {
        matches!(e.kind, Kind::Text | Kind::Table | Kind::Secret)
    }),
    ("Links", Sign::Link, |e| e.kind == Kind::Link),
    ("Pictures", Sign::Picture, |e| e.kind == Kind::Picture),
    ("Code", Sign::Code, |e| e.kind == Kind::Code),
    ("Colours", Sign::Palette, |e| e.kind == Kind::Colour),
    ("Files", Sign::File, |e| e.kind == Kind::Files),
    ("Pinned", Sign::Pushpin, |e| e.pinned),
];

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    Day(SharedString),
    /// By its place among the rows.
    Row(usize),
}

pub(super) struct Level {
    /// What led here.
    was: Option<Was>,
    /// Chosen to come out one after the other.
    pub taken: Vec<u64>,
    /// Only these, of [`SORTS`].
    pub sort: Option<usize>,
    pub lines: Vec<Line>,
    /// The one that is shown large, and all of its words once they were read.
    /// A secret's only when the person wanted to see it.
    pub shown: Option<(u64, Option<SharedString>)>,
}

/// Waits until the person said whether Zephium may paste for them.
pub(super) struct Pastes {
    ids: Vec<u64>,
    plain: bool,
    pub yes: bool,
    pub since: std::time::Instant,
}

fn local(at: i64) -> Option<jiff::Zoned> {
    let at = jiff::Timestamp::from_millisecond(at).ok()?;
    Some(at.to_zoned(jiff::tz::TimeZone::system()))
}

fn day(at: i64) -> Option<Date> {
    let at = local(at)?;
    Date::new(at.year() as u16, at.month() as u8, at.day() as u8)
}

/// "Now", "5 min", "14:20", "Yesterday", "Mon", "14 Mar".
pub(super) fn when(at: i64) -> String {
    let ago = (jiff::Timestamp::now().as_millisecond() - at) / 60_000;
    if ago < 1 {
        return "Now".into();
    } else if ago < 60 {
        return format!("{ago} min");
    }
    match (day(at), local(at)) {
        (Some(day), Some(at)) if day == today() => at.strftime("%H:%M").to_string(),
        (Some(day), _) => words::say_day(day, today()),
        _ => String::new(),
    }
}

/// The first line that says something, its spaces drawn together.
fn line(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let words = line.unwrap_or_default().split_whitespace();
    let mut out = String::new();
    for word in words {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > 200 {
            break;
        }
    }
    out
}

const DOTS: &str = "••••••••••••";

/// It is a picture with words in it.
pub(super) fn is_written(entry: &Entry) -> bool {
    let some = |words: &String| !words.trim().is_empty();
    entry.kind == Kind::Picture && entry.words.as_ref().is_some_and(some)
}

/// A secret isn't said, but a link says where it goes.
fn secret(entry: &Entry) -> String {
    if entry.head.is_empty() {
        DOTS.to_owned()
    } else {
        format!("Link to {}, with a secret in it", entry.head)
    }
}

fn file(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

impl Copied {
    /// Only these pictures stay.
    fn hold(&mut self, stays: impl Fn(u64, u32) -> bool) {
        let gone = &mut self.gone;
        self.pictures.retain(|(id, side), picture| {
            let stays = stays(*id, *side);
            if !stays {
                gone.extend(picture.take());
            }
            stays
        });
    }

    /// Only these rows are seen.
    pub fn seen(&mut self, ids: &[u64]) {
        self.hold(|id, side| side != ROW || ids.contains(&id));
    }
}

/// The page's title, without the name of its site.
pub(super) fn own_title(url: &str, title: &str) -> String {
    let address = zephium_find::pages::address(url).unwrap_or_default();
    let host = address.split(['/', '?', ':']).next();
    zephium_core::item::title_without_site(title, host.unwrap_or_default()).to_owned()
}

/// All that was copied, the last one first, with their rows.
fn known(clips: &Clips, cx: &App) -> Task<Arc<[Known]>> {
    let all = clips.list(cx);
    cx.background_spawn(async move {
        let known = |entry: Entry| Known {
            row: row(&entry),
            day: day(entry.at),
            entry,
        };
        all.await.into_iter().map(known).collect()
    })
}

fn row(entry: &Entry) -> Found {
    let from = entry
        .page
        .as_ref()
        .map(|(url, title)| match title.is_empty() {
            true => zephium_find::pages::address(url).unwrap_or_default(),
            false => own_title(url, title),
        })
        .filter(|page| !page.is_empty())
        .or_else(|| entry.app.as_ref().map(|app| app.1.clone()))
        .unwrap_or_default();
    let name = match entry.kind {
        Kind::Secret => secret(entry),
        Kind::Link => {
            let address = entry.head.trim();
            zephium_find::pages::address(address).unwrap_or_else(|| address.to_owned())
        }
        Kind::Picture => {
            let kind = if entry.shot { "Screenshot" } else { "Picture" };
            let words = entry.words.as_deref().map(line).unwrap_or_default();
            match (words.is_empty(), from.is_empty()) {
                (false, _) => format!("{kind}: {words}"),
                (true, false) => format!("{kind} from {from}"),
                (true, true) => kind.to_owned(),
            }
        }
        Kind::Files => {
            let first = file(entry.head.lines().next().unwrap_or_default());
            match entry.many {
                0 | 1 => first.to_owned(),
                many => format!("{first} and {} more", many - 1),
            }
        }
        Kind::Table => {
            let row = entry.head.lines().find(|line| !line.trim().is_empty());
            let cells = row.unwrap_or_default().split('\t').map(str::trim);
            cells.collect::<Vec<_>>().join(" · ")
        }
        Kind::Text | Kind::Colour | Kind::Code => line(&entry.head),
    };
    let what = What::Copied(entry.id);
    Found {
        key: what.key(),
        what,
        name,
        detail: from,
        tag: Some("Copied".into()),
        url: None,
        score: 0.,
        goes: false,
        leads: true,
    }
}

impl Copied {
    pub fn end(&mut self) -> Option<Was> {
        self.level.take()?.was
    }
}

impl Launcher {
    pub(super) fn entry(&self, id: u64) -> Option<&Entry> {
        let mut all = self.copied.all.iter().map(|known| &known.entry);
        all.find(|entry| entry.id == id)
    }

    pub(super) fn is_secret(&self, id: u64) -> bool {
        self.entry(id)
            .is_none_or(|entry| entry.kind == Kind::Secret)
    }

    /// The launcher opens: what was copied is read, and nothing of it was
    /// held until now.
    pub(super) fn read_copied(&mut self, cx: &mut Context<Self>) {
        let Some(clips) = Clips::of(cx).filter(|clips| clips.stand() != Stand::Off) else {
            return;
        };
        let just = clips.just(cx);
        let coming = match just {
            Just::Nothing => None,
            Just::There(id) => {
                self.copied.just = Some(Some(id));
                None
            }
            Just::Coming(read) => {
                self.copied.just = Some(None);
                Some(read)
            }
        };
        self.copied.reads = Some(cx.spawn(async move |this, cx| {
            let known = cx.update(|cx| known(&clips, cx)).await;
            let came = |this: &mut Self, all, cx: &mut Context<Self>| {
                this.copied.all = all;
                this.copied_came(cx);
            };
            if this.update(cx, |this, cx| came(this, known, cx)).is_err() {
                return;
            }
            let Some(coming) = coming else { return };
            let id = coming.await;
            let all = cx.update(|cx| self::known(&clips, cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.copied.just = id.map(Some);
                came(this, all, cx);
            });
        }));
    }

    /// The rows are made anew where they are only about what was copied.
    fn copied_came(&mut self, cx: &mut Context<Self>) {
        if self.copied.level.is_some() && self.with.is_none() {
            let chosen = self.chosen().map(|row| row.what.clone());
            let now = self.at;
            self.list_pieces();
            // The same one, wherever it is now; if it is gone, its neighbour.
            let there = self
                .rows
                .iter()
                .position(|row| Some(&row.what) == chosen.as_ref());
            self.at = match (there, now) {
                (Some(at), _) => At::Row(at),
                (None, At::Row(at)) => At::Row(at.min(self.rows.len().saturating_sub(1))),
                _ => At::Row(0),
            };
        }
        cx.notify();
    }

    /// Reads them again after one of them was changed.
    pub(super) fn reread_copied(&mut self, cx: &mut Context<Self>) {
        let Some(clips) = Clips::of(cx) else { return };
        self.copied.reads = Some(cx.spawn(async move |this, cx| {
            let all = cx.update(|cx| known(&clips, cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.copied.all = all;
                this.copied_came(cx);
            });
        }));
    }

    /// The list is about what was copied now.
    pub(super) fn open_copied(
        &mut self,
        on: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let days = Clips::of(cx).map_or(DAYS[1], |clips| clips.rules().days);
        self.copied.days = DAYS.iter().position(|d| *d == days).unwrap_or(1);
        let was = self.up_from_here(cx);
        self.copied.level = Some(Level {
            was: Some(was),
            taken: Vec::new(),
            sort: None,
            lines: Vec::new(),
            shown: None,
        });
        self.write("", window, cx);
        self.answer(cx);
        let is = |row: &Found| on.is_some_and(|id| row.what == What::Copied(id));
        if let Some(at) = self.rows.iter().position(is) {
            self.at = At::Row(at);
            self.scroll_to_chosen();
        }
    }

    /// By a key of their own. Whether it wasn't about them already.
    pub(super) fn turn_to_copied(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let turns = self.copied.level.is_none();
        if turns {
            self.open_copied(None, window, cx);
        }
        turns
    }

    /// One step back: from what was taken, and then to what led here.
    pub(super) fn leave_copied(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(level) = &mut self.copied.level else {
            return;
        };
        if !level.taken.is_empty() {
            level.taken.clear();
            return cx.notify();
        }
        let was = level.was.take();
        self.copied.level = None;
        if let Some(was) = was {
            self.be_again(was, window, cx);
        }
    }

    /// Those that fit the words, the last one first unless the words say more.
    /// Whether they lie by day is told as well.
    fn fitting(&self, typed: &str) -> (Vec<(f32, &Known)>, bool) {
        let start = crate::shell::places::week_start();
        let days = words::past(typed, today(), start);
        let (rest, days) = match days {
            Some((rest, first, last)) => (rest, Some((first, last))),
            None => (typed.to_owned(), None),
        };
        let asked = Asked::new(&rest);
        let sort = self.copied.level.as_ref().and_then(|level| level.sort);
        let sorted = |one: &&Known| sort.is_none_or(|sort| SORTS[sort].2(&one.entry));
        let within = |one: &&Known| {
            days.is_none_or(|(first, last)| one.day.is_some_and(|day| first <= day && day <= last))
        };
        let fit = |one| {
            if asked.is_empty() {
                return Some((0., one));
            }
            let one: &Known = one;
            let entry = &one.entry;
            let mut called = kinds(entry.kind).to_vec();
            if entry.kind == Kind::Secret && !entry.head.is_empty() {
                called.extend(kinds(Kind::Link));
            }
            if entry.pinned {
                called.push("pinned");
            }
            if entry.shot {
                called.push("screenshot");
            }
            if entry.far {
                called.extend(["phone", "device"]);
            }
            let (url, title) = entry.page.clone().unwrap_or_default();
            let own = self.title_of(entry).unwrap_or_default();
            let fits = asked.fits(&Piece {
                text: &format!(
                    "{}\n{own}\n{}",
                    entry.head,
                    entry.words.as_deref().unwrap_or_default()
                ),
                kinds: &called,
                app: entry.app.as_ref().map_or("", |app| &app.1),
                page: &title,
                address: &url,
            })?;
            Some((fits, one))
        };
        let mut found: Vec<_> = self
            .copied
            .all
            .iter()
            .filter(sorted)
            .filter(within)
            .filter_map(fit)
            .collect();
        // Only a much better one comes before a later one.
        found.sort_by_key(|(fit, _)| *fit < 60. && !asked.is_empty());
        (found, asked.is_empty())
    }

    /// What a copied link is called, if the person was there.
    pub(super) fn title_of(&self, entry: &Entry) -> Option<String> {
        if entry.kind != Kind::Link {
            return None;
        }
        let mind = self.around.mind();
        let known = mind.pages.at(entry.head.trim())?;
        Some(known.title.to_owned()).filter(|title| !title.is_empty())
    }

    /// One of them as a row.
    fn piece(&self, one: &Known) -> Found {
        let mut row = one.row.clone();
        if let Some(title) = self.title_of(&one.entry) {
            row.name = title;
        }
        row
    }

    pub(super) fn name_of(&self, id: u64) -> String {
        let one = self.copied.all.iter().find(|one| one.entry.id == id);
        one.map(|one| self.piece(one).name).unwrap_or_default()
    }

    /// The rows of the list that is about them.
    pub(super) fn pieces(&mut self) {
        self.phrases.clear();
        self.web = None;
        self.list_pieces();
        self.at = At::Row(0);
        self.by_keys = true;
        self.copied.list.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn list_pieces(&mut self) {
        let (found, by_day) = self.fitting(self.typed.trim());
        let mut lines = Vec::with_capacity(found.len() + 8);
        let mut last = None;
        for (i, (_, one)) in found.iter().enumerate() {
            let day = one.day.filter(|_| by_day);
            if let Some(day) = day.filter(|day| last != Some(*day)) {
                lines.push(Line::Day(words::say_day(day, today()).into()));
                last = Some(day);
            }
            lines.push(Line::Row(i));
        }
        self.rows = found.iter().map(|(_, one)| self.piece(one)).collect();
        if let Some(level) = &mut self.copied.level {
            level.lines = lines;
        }
    }

    /// The chosen one is in sight, and so is the day above the first one.
    pub(super) fn scroll_in_copied(&self) {
        let (At::Row(at), Some(level)) = (self.at, &self.copied.level) else {
            return;
        };
        let line = level.lines.iter().position(|line| *line == Line::Row(at));
        let line = if at == 0 { Some(0) } else { line };
        if let Some(line) = line {
            let list = &self.copied.list;
            let above = -list.0.borrow().base_handle.offset().y;
            // The list begins a little above where it is seen: what is the
            // first one there shows whole when the one before it is there too.
            let first = Hit::height() * line as f32 <= above;
            let line = line.saturating_sub(usize::from(first));
            list.scroll_to_item(line, ScrollStrategy::Nearest);
        }
    }

    /// The kinds there are any of.
    pub(super) fn sorts(&self) -> Vec<usize> {
        let all = &self.copied.all;
        let there = |sort: &usize| all.iter().any(|one| SORTS[*sort].2(&one.entry));
        (0..SORTS.len()).filter(there).collect()
    }

    pub(super) fn only_sort(&mut self, sort: Option<usize>) {
        if let Some(level) = &mut self.copied.level {
            level.sort = sort;
            self.pieces();
        }
    }

    /// The next kind, or all of them again.
    pub(super) fn next_sort(&mut self, on: bool) {
        let mut all = vec![None];
        all.extend(self.sorts().into_iter().map(Some));
        let now = self.copied.level.as_ref().and_then(|level| level.sort);
        let at = all.iter().position(|sort| *sort == now).unwrap_or_default();
        let many = all.len();
        let step = if on { 1 } else { many - 1 };
        self.only_sort(all[(at + step) % many]);
    }

    /// The app it would be pasted to.
    pub(super) fn target(&self) -> Option<String> {
        let front = self.running.first()?;
        let installed = self.computer.installed.borrow();
        let app = installed.iter().find(|app| app.id == *front)?;
        Some(app.name.clone())
    }

    /// All of its words, once they were read. The beginning is there already.
    pub(super) fn whole_of(&mut self, entry: &Entry, cx: &mut Context<Self>) -> SharedString {
        let id = entry.id;
        let Some(level) = &mut self.copied.level else {
            return entry.head.clone().into();
        };
        match &level.shown {
            Some((shown, words)) if *shown == id => {
                return words.clone().unwrap_or_else(|| entry.head.clone().into());
            }
            _ => level.shown = Some((id, None)),
        }
        self.copied.reading = ScrollHandle::new();
        if !entry.is_short() && entry.kind != Kind::Secret {
            self.read_whole(id, cx);
        }
        entry.head.clone().into()
    }

    fn read_whole(&self, id: u64, cx: &mut Context<Self>) {
        let Some(clips) = Clips::of(cx) else { return };
        let whole = clips.whole(id, cx);
        cx.spawn(async move |this, cx| {
            let Some(Content::Text(mut words)) = whole.await else {
                return;
            };
            if let Some((cut, _)) = words.char_indices().nth(READ) {
                words.truncate(cut);
                words.push('…');
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(level) = &mut this.copied.level
                    && let Some((shown, whole)) = &mut level.shown
                    && *shown == id
                {
                    *whole = Some(words.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Back to where it was copied: to the page, and there to the very words
    /// if they are still there.
    pub(super) fn back_there(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((url, _, spot)) = self.entry(id).and_then(|entry| {
            let (url, title) = entry.page.clone()?;
            Some((url, title, entry.spot.clone()))
        }) else {
            return;
        };
        let deed = match self.sources(|s| s.place(&url)) {
            Some(there) if spot.is_none() => Deed::Go(there.what),
            _ => Deed::Return { url, spot },
        };
        self.deed(deed, window, cx);
    }

    pub(super) fn follow(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let link = |entry: &&Entry| entry.kind == Kind::Link;
        if let Some(entry) = self.entry(id).filter(link) {
            let page = What::Page(entry.head.trim().to_owned());
            self.deed(Deed::Go(page), window, cx);
        }
    }

    /// A few of them below everything else that was found, or right after
    /// the search when nothing else was meant.
    pub(super) fn add_pieces(&mut self) {
        let typed = self.typed.trim();
        if typed.chars().count() < LETTERS {
            return;
        }
        let (found, _) = self.fitting(typed);
        let ordinary = |(fit, one): &&(f32, &Known)| *fit >= 60. && one.entry.kind != Kind::Secret;
        let rows: Vec<_> = found
            .iter()
            .filter(ordinary)
            .take(FEW)
            .map(|(_, one)| self.piece(one))
            .collect();
        let searches = matches!(
            self.rows.first().map(|row| &row.what),
            Some(What::Search { .. })
        );
        let at = if searches { 1 } else { self.rows.len() };
        self.rows.splice(at..at, rows);
    }

    /// Takes the chosen one with the others, or leaves it out again, and goes
    /// on to the next.
    pub(super) fn take(&mut self, cx: &mut Context<Self>) {
        let Some(What::Copied(id)) = self.chosen().map(|found| found.what.clone()) else {
            return;
        };
        let many = self.many();
        let Some(level) = &mut self.copied.level else {
            return;
        };
        match level.taken.iter().position(|taken| *taken == id) {
            Some(at) => {
                level.taken.remove(at);
            }
            None => level.taken.push(id),
        }
        if let At::Row(at) = self.at {
            self.at = At::Row((at + 1).min(many.saturating_sub(1)));
            self.scroll_to_chosen();
        }
        cx.notify();
    }

    pub(super) fn taken(&self) -> &[u64] {
        let level = self.copied.level.as_ref();
        level.map_or(&[], |level| &level.taken)
    }

    /// Puts it where the person was: this one, or all that were taken.
    pub(super) fn paste(
        &mut self,
        id: u64,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = self.taken();
        let ids = if taken.is_empty() {
            vec![id]
        } else {
            taken.to_vec()
        };
        let Some(clips) = Clips::of(cx) else { return };
        if clips.explains_paste() {
            self.pastes = Some(Pastes {
                ids,
                plain,
                yes: true,
                since: cx.background_executor().now(),
            });
            return cx.notify();
        }
        let presses = clips.may_paste();
        self.put(ids, plain, presses, window, cx);
    }

    /// The person said whether Zephium may press the keys for them.
    pub(super) fn may_paste(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.pastes.take() else {
            return;
        };
        if let Some(clips) = Clips::of(cx) {
            clips.ask_to_paste(yes, cx);
        }
        self.put(asked.ids, asked.plain, false, window, cx);
    }

    /// Puts it on the clipboard and stays out of the person's app.
    pub(super) fn only_copy(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.put(vec![id], false, false, window, cx);
    }

    fn put(
        &mut self,
        ids: Vec<u64>,
        plain: bool,
        presses: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(clips) = Clips::of(cx).filter(|_| self.doing.is_none()) else {
            return;
        };
        let put = clips.take(ids, plain, cx);
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let put = put.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if put && presses {
                    cx.emit(Asks::Back);
                    clips.paste(cx);
                    return;
                }
                if put {
                    this.with = None;
                    this.write("", window, cx);
                }
                this.said = Some((
                    put,
                    if !put {
                        "It isn’t there any more".into()
                    } else if cfg!(target_os = "macos") {
                        "Copied, press ⌘V".into()
                    } else {
                        "Copied, press Ctrl V".into()
                    },
                ));
                cx.notify();
            });
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| {
                this.doing = None;
                this.said = None;
                if put {
                    this.close(cx);
                }
                cx.notify();
            });
        }));
    }

    /// Turns it on, with the days that were chosen.
    pub(super) fn turn_on_copied(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clips) = Clips::of(cx).filter(|_| self.doing.is_none()) else {
            return;
        };
        let on = match clips.stand() {
            Stand::Off => clips.turn_on(DAYS[self.copied.days], cx),
            Stand::Shut(_) => clips.try_again(cx),
            // What is missing is the system's word.
            Stand::On => {
                crate::outside::open_allows(zephium_system::Allows::Clipboard);
                return cx.emit(Asks::Away);
            }
        };
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            on.await;
            let _ = this.update(cx, |this, cx| {
                this.doing = None;
                this.reread_copied(cx);
                this.answer(cx);
            });
        }));
        cx.notify();
    }

    /// Whether anything can be listed, or it has to be said why not.
    pub(super) fn keeps_copies(&self, cx: &gpui::App) -> bool {
        use zephium_system::clipboard::May;
        Clips::of(cx).is_some_and(|clips| {
            clips.stand() == Stand::On && (clips.may() == May::Read || !self.copied.all.is_empty())
        })
    }

    /// A picture that was copied, `side` large at most. It is read when it is
    /// first drawn.
    pub(super) fn picture_of(
        &mut self,
        id: u64,
        large: bool,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let side = if large { WHOLE } else { ROW };
        if let Some(picture) = self.copied.pictures.get(&(id, side)) {
            return picture.clone();
        }
        let clips = Clips::of(cx)?;
        if large {
            // One is enough: the others are only seen in their rows.
            self.copied.hold(|_, side| side != WHOLE);
        }
        self.copied.pictures.insert((id, side), None);
        let small = clips.small(id, cx);
        cx.spawn(async move |this, cx| {
            let Some(bytes) = small.await else { return };
            let picture = cx
                .background_spawn(async move { crate::media::decode(&bytes, side) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(kept) = this.copied.pictures.get_mut(&(id, side)) {
                    *kept = picture.map(Arc::new);
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }

    /// What is known of it, for what can be done with it.
    pub(super) fn about_piece<'a>(
        &'a self,
        id: u64,
        ways: &'a [String],
    ) -> Option<zephium_find::doing::Piece<'a>> {
        let entry = self.entry(id)?;
        let words = matches!(
            entry.kind,
            Kind::Text | Kind::Link | Kind::Code | Kind::Table | Kind::Secret
        );
        Some(zephium_find::doing::Piece {
            secret: entry.kind == Kind::Secret,
            words,
            dressed: entry.dressed,
            written: is_written(entry),
            link: entry.kind == Kind::Link,
            file: entry.kind == Kind::Files,
            pinned: entry.pinned,
            page: entry.page.is_some(),
            app: entry.app.as_ref().map(|app| app.1.as_str()),
            note: self.here.note.as_ref().map(|note| note.1.as_str()),
            ways,
        })
    }

    /// The other ways to write a colour.
    pub(super) fn ways(&self, id: u64) -> Vec<String> {
        let entry = self.entry(id).filter(|entry| entry.kind == Kind::Colour);
        let Some((written, parts)) = entry.and_then(|entry| {
            let written = entry.head.trim().to_owned();
            let parts = colour(&written)?;
            Some((written, parts))
        }) else {
            return Vec::new();
        };
        let whole = parts.map(|part| (part * 255.).round() as u8);
        let [red, green, blue, over] = whole;
        let mut ways = vec![format!("#{red:02X}{green:02X}{blue:02X}")];
        if over < 255 {
            ways[0] += &format!("{over:02X}");
            let over = (parts[3] * 100.).round();
            ways.push(format!("rgba({red}, {green}, {blue}, {over}%)"));
        } else {
            ways.push(format!("rgb({red}, {green}, {blue})"));
        }
        ways.retain(|way| !way.eq_ignore_ascii_case(&written));
        ways
    }

    /// Something else than pasting it.
    pub(super) fn with_piece(
        &mut self,
        id: u64,
        doing: Doing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.entry(id).cloned() else {
            return;
        };
        match doing {
            Doing::Plain => {
                self.go_back(window, cx);
                self.paste(id, true, window, cx);
            }
            Doing::Take => {
                self.go_back(window, cx);
                self.put(vec![id], false, false, window, cx);
            }
            Doing::Follow => self.follow(id, window, cx),
            Doing::Page => self.back_there(id, window, cx),
            Doing::MakeNote => self.words_of(id, Deed::Note, window, cx),
            // A task is one line; the rest of it would never be read.
            Doing::MakeTask => self.words_of(id, |words| Deed::Task(line(&words)), window, cx),
            Doing::Ask => self.words_of(id, Deed::Ask, window, cx),
            Doing::ToNote => {
                if let Some((note, name)) = self.here.note.clone() {
                    let note = Found::from(&Thing::new(What::Note(note), name, 0.));
                    let add = |words| Deed::With(Box::new(note), Doing::Write(words));
                    self.words_of(id, add, window, cx);
                }
            }
            Doing::Reveal => {
                if let Some(path) = entry.head.lines().next() {
                    crate::outside::reveal(path);
                    cx.emit(Asks::Away);
                }
            }
            Doing::Show => {
                self.go_back(window, cx);
                self.read_whole(id, cx);
            }
            Doing::Keep => {
                self.go_back(window, cx);
                self.changes(cx, move |history| history.keep_held(id).is_some());
            }
            Doing::Pin(pinned) => {
                self.go_back(window, cx);
                self.changes(cx, move |history| history.pin(id, pinned));
            }
            Doing::Remove => {
                self.go_back(window, cx);
                self.remove(id, cx);
            }
            Doing::Never => {
                self.go_back(window, cx);
                if let Some(app) = entry.app {
                    let said = format!("Nothing is kept from {} from now on", app.1);
                    self.changes(cx, move |history| history.never_from(app, true));
                    self.tell(said, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(level) = &mut self.copied.level {
            level.taken.retain(|taken| *taken != id);
        }
        self.changes(cx, move |history| history.forget(id));
    }

    pub(super) fn pin(&mut self, cx: &mut Context<Self>) {
        let Some(What::Copied(id)) = self.chosen().map(|found| found.what.clone()) else {
            return;
        };
        let secret = |entry: &&Entry| entry.kind != Kind::Secret;
        if let Some(pinned) = self.entry(id).filter(secret).map(|entry| !entry.pinned) {
            self.changes(cx, move |history| history.pin(id, pinned));
        }
    }

    fn changes(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&zephium_host::clipboard::History) -> bool + Send + 'static,
    ) {
        let Some(clips) = Clips::of(cx) else { return };
        let done = clips.change(cx, change);
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if done {
                    this.reread_copied(cx);
                } else {
                    this.tell_failed(cx);
                }
            });
        })
        .detach();
    }

    /// Does something with all of its words.
    pub(super) fn words_of(
        &mut self,
        id: u64,
        deed: impl FnOnce(String) -> Deed + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(clips) = Clips::of(cx).filter(|_| self.doing.is_none()) else {
            return;
        };
        let whole = clips.whole(id, cx);
        cx.spawn_in(window, async move |this, cx| {
            let words = match whole.await {
                Some(Content::Text(words)) => words,
                Some(Content::Files(paths)) => paths.join("\n"),
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.with = None;
                this.deed(deed(words), window, cx);
            });
        })
        .detach();
    }
}
