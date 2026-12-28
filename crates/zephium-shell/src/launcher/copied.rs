//! What was copied, in the same line and the same list: found by its words,
//! by what it is and by where it is from, and put back where the person was.
//! It is read when the launcher opens and gone when it closes.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AppContext as _, Context, RenderImage, SharedString, Task, Window};
use zephium_core::product::Date;
use zephium_find::copied::{Asked, Piece};
use zephium_find::doing::Doing;
use zephium_find::{Found, Thing, What};
use zephium_host::clipboard::{colour, Content, Entry, Kind, Stand, DAYS};

use super::{today, Asked as Asks, At, Deed, Launcher};
use crate::clips::{kinds, Clips, Just};
use crate::shell::places::words;

/// Rows at first, and more as somebody goes down.
const MANY: usize = 40;
/// Among other things, only a few.
const FEW: usize = 3;
/// Words somebody types on purpose, not on the way to something else.
const LETTERS: usize = 3;
/// How wide a picture is held for a row, and for the piece above them.
const ROW: u32 = 96;
const WHOLE: u32 = 480;
/// So long the person reads that it was copied.
const SAID: std::time::Duration = std::time::Duration::from_millis(1600);

/// Everything the launcher knows of what was copied.
#[derive(Default)]
pub(super) struct Copied {
    pub all: Arc<[Entry]>,
    /// What was copied a moment ago. Its place is held until it was read.
    pub just: Option<Option<u64>>,
    /// The list is about these and nothing else.
    pub level: Option<Level>,
    /// The days that are said before it is turned on.
    pub days: usize,
    pictures: HashMap<(u64, u32), Option<Arc<RenderImage>>>,
    reads: Option<Task<()>>,
}

pub(super) struct Level {
    /// The words and the row that led here.
    was: (String, At),
    /// Chosen to come out one after the other.
    pub taken: Vec<u64>,
    /// All that fit, of which some are rows.
    fit: Vec<u64>,
    many: usize,
    /// A secret the person wanted to see.
    pub seen: Option<(u64, SharedString)>,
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

impl Launcher {
    pub(super) fn entry(&self, id: u64) -> Option<&Entry> {
        self.copied.all.iter().find(|entry| entry.id == id)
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
            let known = cx.update(|cx| clips.list(cx)).await;
            let came = |this: &mut Self, all: Vec<Entry>, cx: &mut Context<Self>| {
                this.copied.all = all.into();
                this.copied_came(cx);
            };
            if this.update(cx, |this, cx| came(this, known, cx)).is_err() {
                return;
            }
            let Some(coming) = coming else { return };
            let id = coming.await;
            let all = cx.update(|cx| clips.list(cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.copied.just = id.map(Some);
                came(this, all, cx);
            });
        }));
    }

    /// The rows are made anew where they are only about what was copied.
    fn copied_came(&mut self, cx: &mut Context<Self>) {
        if self.copied.level.is_some() && self.with.is_none() {
            let at = self.at;
            self.pieces();
            if let At::Row(i) = at
                && i < self.rows.len()
            {
                self.at = at;
            }
        }
        cx.notify();
    }

    /// Reads them again after one of them was changed.
    pub(super) fn reread_copied(&mut self, cx: &mut Context<Self>) {
        let Some(clips) = Clips::of(cx) else { return };
        self.copied.reads = Some(cx.spawn(async move |this, cx| {
            let all = cx.update(|cx| clips.list(cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.copied.all = all.into();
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
        self.copied.level = Some(Level {
            was: (self.typed.clone(), self.at),
            taken: Vec::new(),
            fit: Vec::new(),
            many: MANY,
            seen: None,
        });
        self.with = None;
        self.stop_looking();
        self.write("", window, cx);
        self.answer(cx);
        let is = |row: &Found| on.is_some_and(|id| row.what == What::Copied(id));
        if let Some(at) = self.rows.iter().position(is) {
            self.at = At::Row(at);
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
        let (typed, at) = level.was.clone();
        self.copied.level = None;
        self.write(&typed, window, cx);
        self.answer(cx);
        if self.typed.trim().is_empty() || matches!(at, At::Row(i) if i < self.many()) {
            self.at = at;
        }
        self.scroll_to_chosen();
    }

    /// Those that fit the words, the last one first unless the words say more.
    fn fitting(&self, typed: &str) -> Vec<(f32, &Entry)> {
        let start = crate::shell::places::week_start();
        let days = words::past(typed, today(), start);
        let (rest, days) = match days {
            Some((rest, first, last)) => (rest, Some((first, last))),
            None => (typed.to_owned(), None),
        };
        let asked = Asked::new(&rest);
        let within = |entry: &&Entry| {
            days.is_none_or(|(first, last)| {
                day(entry.at).is_some_and(|day| first <= day && day <= last)
            })
        };
        let fit = |entry| {
            if asked.is_empty() {
                return Some((0., entry));
            }
            let entry: &Entry = entry;
            let mut called = kinds(entry.kind).to_vec();
            if entry.kind == Kind::Secret && !entry.head.is_empty() {
                called.extend(kinds(Kind::Link));
            }
            if entry.pinned {
                called.push("pinned");
            }
            let (url, title) = entry.page.clone().unwrap_or_default();
            let own = self.title_of(entry).unwrap_or_default();
            let fits = asked.fits(&Piece {
                text: &format!("{}\n{own}", entry.head),
                kinds: &called,
                app: entry.app.as_ref().map_or("", |app| &app.1),
                page: &title,
                address: &url,
            })?;
            Some((fits, entry))
        };
        let mut found: Vec<_> = self
            .copied
            .all
            .iter()
            .filter(within)
            .filter_map(fit)
            .collect();
        // Only a much better one comes before a later one.
        found.sort_by_key(|(fit, _)| *fit < 60. && !asked.is_empty());
        found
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
    fn piece(&self, entry: &Entry) -> Found {
        let from = entry
            .page
            .as_ref()
            .map(|(url, title)| match title.is_empty() {
                true => zephium_find::pages::address(url).unwrap_or_default(),
                false => title.clone(),
            })
            .filter(|page| !page.is_empty())
            .or_else(|| entry.app.as_ref().map(|app| app.1.clone()))
            .unwrap_or_default();
        let name = match entry.kind {
            Kind::Secret => secret(entry),
            Kind::Link => self.title_of(entry).unwrap_or_else(|| {
                let address = entry.head.trim();
                zephium_find::pages::address(address).unwrap_or_else(|| address.to_owned())
            }),
            Kind::Picture => match entry.sides {
                Some([wide, high]) => format!("Picture, {wide} × {high}"),
                None => "Picture".to_owned(),
            },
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
        let mut found = Found::from(&Thing::new(What::Copied(entry.id), name, 0.).detail(from));
        found.tag = Some("Copied".into());
        found
    }

    pub(super) fn name_of(&self, entry: &Entry) -> String {
        self.piece(entry).name
    }

    /// The rows of the list that is about them.
    pub(super) fn pieces(&mut self) {
        let fit: Vec<u64> = {
            let found = self.fitting(self.typed.trim());
            found.iter().map(|(_, entry)| entry.id).collect()
        };
        if let Some(level) = &mut self.copied.level {
            level.fit = fit;
            level.many = MANY;
        }
        self.phrases.clear();
        self.web = None;
        self.show_pieces();
        self.at = At::Row(0);
        self.by_keys = true;
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    fn show_pieces(&mut self) {
        let Some(level) = &self.copied.level else {
            return;
        };
        let shown = level.fit.iter().take(level.many);
        self.rows = shown
            .filter_map(|id| Some(self.piece(self.entry(*id)?)))
            .collect();
    }

    /// Somebody is near the last row, and there are more.
    pub(super) fn more_pieces(&mut self) -> bool {
        let Some(level) = &mut self.copied.level else {
            return false;
        };
        if self.with.is_some() || level.fit.len() <= level.many {
            return false;
        }
        level.many += MANY;
        self.show_pieces();
        true
    }

    /// A few of them below everything else that was found, or right after
    /// the search when nothing else was meant.
    pub(super) fn add_pieces(&mut self) {
        let typed = self.typed.trim();
        if typed.chars().count() < LETTERS {
            return;
        }
        let found = self.fitting(typed);
        let ordinary = |(fit, entry): &&(f32, &Entry)| *fit >= 60. && entry.kind != Kind::Secret;
        let rows: Vec<_> = found
            .iter()
            .filter(ordinary)
            .take(FEW)
            .map(|(_, entry)| self.piece(entry))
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
                    this.fold(cx);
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
                zephium_system::open_allows(zephium_system::Allows::Clipboard);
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
            let own = |(_, held): &(u64, u32), _: &mut Option<_>| *held != WHOLE;
            self.copied.pictures.retain(own);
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
            link: entry.kind == Kind::Link,
            file: entry.kind == Kind::Files,
            pinned: entry.pinned,
            page: entry.page.as_ref().map(|page| page.1.as_str()),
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
        let Some(clips) = Clips::of(cx) else { return };
        match doing {
            Doing::Plain => {
                self.go_back(window, cx);
                self.paste(id, true, window, cx);
            }
            Doing::Take => {
                self.go_back(window, cx);
                self.put(vec![id], false, false, window, cx);
            }
            Doing::Follow => {
                let page = What::Page(entry.head.trim().to_owned());
                self.deed(Deed::Go(page), window, cx);
            }
            Doing::Page => {
                if let Some((url, _)) = entry.page {
                    let there = self.sources(|s| s.place(&url));
                    let what = there.map_or(What::Page(url), |found| found.what);
                    self.deed(Deed::Go(what), window, cx);
                }
            }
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
                    zephium_system::reveal(path);
                    cx.emit(Asks::Away);
                }
            }
            Doing::Show => {
                let whole = clips.whole(id, cx);
                self.go_back(window, cx);
                cx.spawn(async move |this, cx| {
                    let Some(Content::Text(words)) = whole.await else {
                        return;
                    };
                    let _ = this.update(cx, |this, cx| {
                        if let Some(level) = &mut this.copied.level {
                            level.seen = Some((id, words.into()));
                            cx.notify();
                        }
                    });
                })
                .detach();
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
