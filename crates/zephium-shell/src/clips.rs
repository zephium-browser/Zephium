//! What was copied, for every window and the launcher: it looks whether
//! something new was copied, has it kept, and puts things back where the
//! person pastes them. It does nothing at all until they turn it on.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, AsyncApp, Global, Task};
use zephium_host::clipboard::{kind_of, Content, Entry, History, Kind, New, Opened, Rules, Stand};
use zephium_host::spot::Spot;
use zephium_system::clipboard as board;
use zephium_system::clipboard::May;
use zephium_system::Clipboard;

/// Between two looks at the count while somebody works.
const OFTEN: Duration = Duration::from_millis(700);
/// The same when nobody touched the computer for a while, and for long.
const SELDOM: Duration = Duration::from_secs(2);
const RARELY: Duration = Duration::from_secs(10);
/// A private window's things are its own a little longer than it is in front.
const AFTER_PRIVATE: Duration = Duration::from_secs(1);
/// The longest side of a picture as it is shown, in the points of a fine
/// screen.
pub(crate) const SMALL: u32 = 960;
/// What is kept isn't counted more often than this.
const COUNTS: Duration = Duration::from_secs(5);
/// A page that doesn't say soon where the words stood isn't waited for.
const SAYS: Duration = Duration::from_secs(1);
/// Nobody waits for anything when nobody touched the computer for so long.
const RESTS: Duration = Duration::from_secs(20);
/// So long something was just copied.
const JUST: Duration = Duration::from_secs(120);
/// The app a person came from needs this long to have its keyboard back.
const COMES_BACK: Duration = Duration::from_millis(90);

/// What Zephium knows of its own windows.
#[derive(Clone, Debug, Default)]
pub struct Front {
    /// One of them is in front of everything else.
    pub ours: bool,
    pub private: bool,
    /// The address and the title of the page in front.
    pub page: Option<(String, String)>,
}

/// The system's part of it. A run for trying things out brings its own.
#[derive(Clone, Copy)]
pub struct Hands {
    pub may_paste: fn() -> bool,
    pub ask_to_paste: fn(),
    pub paste: fn() -> bool,
    pub in_front: fn() -> Option<(String, String)>,
    pub untouched: fn() -> Duration,
}

impl Hands {
    /// Knows and does nothing.
    pub fn none() -> Self {
        Self {
            may_paste: || false,
            ask_to_paste: || {},
            paste: || false,
            in_front: || None,
            untouched: || Duration::ZERO,
        }
    }

    pub fn of_the_person() -> Self {
        Self {
            may_paste: board::may_paste,
            ask_to_paste: board::ask_to_paste,
            paste: board::paste,
            in_front: board::in_front,
            untouched: board::untouched,
        }
    }
}

/// What was seen at the last look.
struct Seen {
    count: i64,
    front: Option<(String, String)>,
    at: Instant,
}

type AsksFront = Box<dyn Fn(&App) -> Front>;
/// The address of the page in front, and where the words chosen in it stand.
type Spots = (String, tokio::sync::oneshot::Receiver<Option<Spot>>);
type AsksSpot = Box<dyn Fn(&App) -> Option<Spots>>;

pub struct Clips {
    board: Clipboard,
    history: Arc<History>,
    /// Asked while things are drawn, when the history may be busy.
    passing: bool,
    front: AsksFront,
    spot: OnceCell<AsksSpot>,
    hands: Hands,
    seen: RefCell<Seen>,
    /// A private window was in front then.
    private: Cell<Option<Instant>>,
    private_panel: Cell<bool>,
    last: Cell<Option<(u64, Instant)>>,
    watches: RefCell<Option<Task<()>>>,
    #[cfg(windows)]
    changes: RefCell<Option<async_channel::Receiver<()>>>,
    /// There may be pictures whose words nobody has read.
    unread: Cell<bool>,
    reads: RefCell<Option<Task<()>>>,
    /// How much is kept, and when that was counted.
    counted: Rc<Cell<Option<(usize, u64)>>>,
    counted_at: Cell<Option<Instant>>,
}

struct Shared(Rc<Clips>);
impl Global for Shared {}

/// What the person copied last, as far as it is known when they ask.
pub enum Just {
    Nothing,
    There(u64),
    /// It is being read. Nothing comes of it if it isn't for keeping.
    Coming(Task<Option<u64>>),
}

impl Clips {
    pub fn new(
        board: Clipboard,
        history: History,
        hands: Hands,
        front: impl Fn(&App) -> Front + 'static,
        cx: &App,
    ) -> Rc<Self> {
        let seen = Seen {
            count: board.count(),
            front: None,
            at: cx.background_executor().now(),
        };
        Rc::new(Self {
            board,
            passing: history.passes(),
            history: Arc::new(history),
            front: Box::new(front),
            spot: OnceCell::new(),
            hands,
            seen: RefCell::new(seen),
            private: Cell::new(None),
            private_panel: Cell::new(false),
            last: Cell::new(None),
            watches: RefCell::new(None),
            #[cfg(windows)]
            changes: RefCell::default(),
            unread: Cell::new(true),
            reads: RefCell::new(None),
            counted: Rc::default(),
            counted_at: Cell::new(None),
        })
    }

    /// Who knows where the words stand that were just copied from a page.
    pub fn with_spots(self: Rc<Self>, ask: impl Fn(&App) -> Option<Spots> + 'static) -> Rc<Self> {
        let _ = self.spot.set(Box::new(ask));
        self
    }

    /// The one everything in this program asks from now on.
    pub fn share(self: &Rc<Self>, cx: &mut App) {
        cx.set_global(Shared(self.clone()));
        let history = self.history.clone();
        cx.on_app_quit(move |_| {
            history.end();
            async {}
        })
        .detach();
        self.watch(cx);
    }

    pub fn of(cx: &App) -> Option<Rc<Self>> {
        cx.try_global::<Shared>().map(|shared| shared.0.clone())
    }

    pub fn stand(&self) -> Stand {
        self.history.stand()
    }

    pub fn rules(&self) -> Rules {
        self.history.rules()
    }

    /// Nothing of it is there any more when Zephium quits.
    pub fn is_passing(&self) -> bool {
        self.passing
    }

    /// What the system says about reading it.
    pub fn may(&self) -> May {
        self.board.may()
    }

    pub fn may_paste(&self) -> bool {
        (self.hands.may_paste)()
    }

    /// The first time, the person is told what this is for before the system
    /// asks them.
    pub fn explains_paste(&self) -> bool {
        !self.may_paste() && !self.rules().asked_to_paste
    }

    /// Has the system ask, once and because the person said so.
    pub fn ask_to_paste(&self, wanted: bool, cx: &App) {
        if wanted {
            (self.hands.ask_to_paste)();
        }
        let history = self.history.clone();
        cx.background_spawn(async move { history.asked_to_paste() })
            .detach();
    }

    /// A private window came to the front, or left it.
    pub fn private_window(&self, cx: &App) {
        self.private.set(Some(cx.background_executor().now()));
    }

    pub(crate) fn private_panel(&self, open: bool, cx: &App) {
        self.private_panel.set(open);
        self.private_window(cx);
        self.last.set(None);
    }

    /// With no workspace there is no page selection to sample. Sleep until
    /// Windows reports a change. Resume picture indexing with the workspace.
    #[cfg(windows)]
    pub fn windowless(&self, changes: Option<async_channel::Receiver<()>>) {
        self.changes.replace(changes);
    }

    /// Looks at the count as long as it is on, and only at the count.
    fn watch(self: &Rc<Self>, cx: &mut App) {
        if self.stand() != Stand::On {
            self.watches.take();
            return;
        }
        if self.watches.borrow().is_some() {
            return;
        }
        let this = Rc::downgrade(self);
        let watches = cx.spawn(async move |cx| loop {
            let Some(wait) = this.upgrade().map(|this| match (this.hands.untouched)() {
                ago if ago < Duration::from_secs(30) => OFTEN,
                ago if ago < Duration::from_secs(300) => SELDOM,
                _ => RARELY,
            }) else {
                return;
            };
            #[cfg(windows)]
            let changes = this
                .upgrade()
                .and_then(|this| this.changes.borrow().clone());
            #[cfg(windows)]
            if let Some(changes) = changes {
                if changes.recv().await.is_err() {
                    return;
                }
            } else {
                cx.background_executor().timer(wait).await;
            }
            #[cfg(not(windows))]
            cx.background_executor().timer(wait).await;
            let Some(this) = this.upgrade() else { return };
            if this.stand() != Stand::On {
                this.watches.take();
                return;
            }
            if let Some(read) = cx.update(|cx| this.look(cx)) {
                read.await;
            } else if this.unread.get() && (this.hands.untouched)() >= RESTS {
                cx.update(|cx| this.read_words(cx));
            }
        });
        self.watches.replace(Some(watches));
    }

    /// Reads what is written in a picture, one at a time, while nobody works
    /// here and the battery isn't asked for it.
    fn read_words(self: &Rc<Self>, cx: &mut App) {
        if self.reads.borrow().is_some() {
            return;
        }
        let history = self.history.clone();
        let read = cx.background_spawn(async move {
            if !zephium_system::power::on_mains() {
                return true;
            }
            let Some((id, picture)) = history.unread() else {
                return false;
            };
            let looked = zephium_system::look(&picture, 1, true);
            let words = looked.and_then(|looked| looked.words);
            history.has_words(id, words.unwrap_or_default());
            true
        });
        let this = Rc::downgrade(self);
        let reads = cx.spawn(async move |_| {
            let more = read.await;
            if let Some(this) = this.upgrade() {
                this.unread.set(more);
                this.reads.take();
            }
        });
        self.reads.replace(Some(reads));
    }

    /// Reads what is new on it, unless it isn't ours to keep.
    fn look(self: &Rc<Self>, cx: &mut App) -> Option<Task<Option<u64>>> {
        let now = cx.background_executor().now();
        let count = self.board.count();
        let front = (self.hands.in_front)();
        let ours = (self.front)(cx);
        if ours.private || self.private_panel.get() {
            self.private.set(Some(now));
        }
        let seen = self.seen.replace(Seen {
            count,
            front: front.clone(),
            at: now,
        });
        if seen.count == count {
            return None;
        }
        self.last.set(None);
        let private = self
            .private
            .get()
            .is_some_and(|at| at + AFTER_PRIVATE >= seen.at);
        if self.stand() != Stand::On || private || self.may() != May::Read {
            return None;
        }
        // It was copied somewhere between the two looks.
        let takes = |app: &Option<(String, String)>| {
            let id = app.as_ref().map(|(id, _)| id.as_str());
            self.history.takes_from(id)
        };
        if !takes(&seen.front) || !takes(&front) {
            return None;
        }
        let soon = now - seen.at < SELDOM;
        let app = seen.front.filter(|_| soon).or(front);
        let page = ours.page.filter(|_| ours.ours);
        // Asked now, while what was copied is still what is chosen there.
        let spots = page.as_ref().and_then(|_| self.spot.get()?(cx));
        let (history, board) = (self.history.clone(), self.board.clone());
        let late = cx.background_executor().timer(SAYS);
        let read = cx.background_spawn(async move {
            let mut new = read(&board, count, app, page)?;
            if let Some((address, says)) = spots
                && new.page.as_ref().is_some_and(|page| page.0 == address)
                && let Content::Text(words) = &new.content
            {
                use futures_util::future::{select, Either};
                let spot = match select(says, std::pin::pin!(late)).await {
                    Either::Left((says, _)) => says.ok().flatten(),
                    Either::Right(_) => None,
                };
                new.spot = spot.filter(|spot| is_of(words, spot));
            }
            history.keep(new)
        });
        let this = Rc::downgrade(self);
        Some(cx.spawn(async move |cx| {
            let id = read.await;
            if let (Some(id), Some(this)) = (id, this.upgrade()) {
                this.last.set(Some((id, now)));
                this.unread.set(true);
                this.tidy(cx);
            }
            id
        }))
    }

    /// What was held for a moment goes when it is over, not when somebody
    /// looks the next time.
    fn tidy(&self, cx: &AsyncApp) {
        let history = Arc::downgrade(&self.history);
        let executor = cx.background_executor().clone();
        cx.background_spawn(async move {
            while let Some(next) = history.upgrade().and_then(|history| history.tidy()) {
                executor.timer(next + Duration::from_millis(50)).await;
            }
        })
        .detach();
    }

    /// What was copied last, if that was a moment ago.
    pub fn just(self: &Rc<Self>, cx: &mut App) -> Just {
        if let Some(read) = self.look(cx) {
            return Just::Coming(read);
        }
        let now = cx.background_executor().now();
        match self.last.get().filter(|(_, at)| now - *at < JUST) {
            Some((id, _)) => Just::There(id),
            None => Just::Nothing,
        }
    }

    /// All there is, the last thing first.
    pub fn list(&self, cx: &App) -> Task<Vec<Entry>> {
        self.ask(cx, |history| history.list())
    }

    pub fn whole(&self, id: u64, cx: &App) -> Task<Option<Content>> {
        self.ask(cx, move |history| Some(history.whole(id)?.0))
    }

    /// How many things are kept, and how many bytes they take, as it was when
    /// it was counted last.
    pub fn counted(&self) -> Option<(usize, u64)> {
        self.counted.get()
    }

    /// Counts it again, unless that was only just done.
    pub fn count(&self, cx: &App) -> Option<Task<bool>> {
        let now = cx.background_executor().now();
        let fresh = |at: Instant| now - at < COUNTS;
        if self.counted_at.get().is_some_and(fresh) {
            return None;
        }
        self.counted_at.set(Some(now));
        let (counted, used) = (self.counted.clone(), self.ask(cx, History::used));
        Some(cx.spawn(async move |_| {
            counted.set(Some(used.await));
            true
        }))
    }

    /// Its picture, small.
    pub fn small(&self, id: u64, cx: &App) -> Task<Option<Opened>> {
        self.ask(cx, move |history| history.small(id))
    }

    fn ask<R: Send + 'static>(
        &self,
        cx: &App,
        ask: impl FnOnce(&History) -> R + Send + 'static,
    ) -> Task<R> {
        let history = self.history.clone();
        cx.background_spawn(async move { ask(&history) })
    }

    pub fn change(
        &self,
        cx: &App,
        change: impl FnOnce(&History) -> bool + Send + 'static,
    ) -> Task<bool> {
        self.ask(cx, change)
    }

    /// Begins to keep what is copied. What lies there now was copied before
    /// they said so: it is read once, so that the system asks now if it has
    /// to, and is let go of.
    pub fn turn_on(self: &Rc<Self>, days: u16, cx: &mut App) -> Task<bool> {
        let (history, board) = (self.history.clone(), self.board.clone());
        let on = cx.background_spawn(async move {
            let on = history.turn_on();
            history.keep_for(days);
            leave_out(&history);
            if on && board.may() == May::AskFirst {
                let _ = board.read();
            }
            on
        });
        self.begin(on, cx)
    }

    pub fn try_again(self: &Rc<Self>, cx: &mut App) -> Task<bool> {
        let again = self.ask(cx, |history| history.try_again());
        self.begin(again, cx)
    }

    fn begin(self: &Rc<Self>, on: Task<bool>, cx: &mut App) -> Task<bool> {
        let this = self.clone();
        cx.spawn(async move |cx| {
            let on = on.await;
            cx.update(|cx| {
                this.seen.borrow_mut().count = this.board.count();
                this.watch(cx);
            });
            on
        })
    }

    pub fn turn_off(&self, cx: &App) -> Task<bool> {
        self.watches.take();
        self.last.set(None);
        self.ask(cx, |history| history.turn_off())
    }

    pub fn clear(&self, cx: &App) -> Task<bool> {
        self.last.set(None);
        self.ask(cx, |history| {
            let done = history.clear();
            leave_out(history);
            done
        })
    }

    /// Texts that are kept to be pasted again and again, each with its name
    /// and the short word for it. It says how many there are now.
    pub fn bring(&self, all: Vec<(String, String, String)>, cx: &App) -> Task<Option<usize>> {
        self.ask(cx, move |history| history.bring(all))
    }

    /// Words Zephium itself was asked to copy.
    pub fn copy(self: &Rc<Self>, words: String, cx: &App) -> Task<bool> {
        let (history, board) = (self.history.clone(), self.board.clone());
        let private = self.private_panel.get() || (self.front)(cx).private;
        let put = cx.background_spawn(async move {
            if private {
                return (board.put(&[board::Content::Text(words)], &[], true), None);
            }
            let concealed = kind_of(&words) == Kind::Secret;
            let content = board::Content::Text(words.clone());
            let count = board.put(&[content], &[], concealed);
            let id = history.keep(New {
                app: Some((own(), "Zephium".to_owned())),
                ..New::of(Content::Text(words))
            });
            (count, id)
        });
        let this = self.clone();
        cx.spawn(async move |cx| {
            let (count, id) = put.await;
            this.put_there(count);
            if let Some(id) = id {
                this.last.set(Some((id, cx.background_executor().now())));
            }
            count.is_some()
        })
    }

    /// Puts these on the clipboard, in this order. Words become one text, a
    /// line each. `plain` leaves only words, where there are any.
    pub fn take(self: &Rc<Self>, ids: Vec<u64>, plain: bool, cx: &App) -> Task<bool> {
        let (history, board) = (self.history.clone(), self.board.clone());
        let private = self.private_panel.get();
        let put = cx.background_spawn(async move {
            let all = ids.into_iter().map(|id| {
                let whole = history.whole(id)?;
                // Of a picture, plain, are the words in it.
                let words = matches!(whole.0, Content::Picture(_)).then(|| history.words_in(id));
                Some(match words.flatten().filter(|_| plain) {
                    Some(words) => (Content::Text(words), Vec::new()),
                    None => whole,
                })
            });
            let all: Option<Vec<_>> = all.collect();
            let all = all?;
            // Whatever looked like a secret once is one for other programs too.
            let concealed = all.iter().any(|(content, _)| {
                matches!(content, Content::Text(text) if kind_of(text) == Kind::Secret)
            });
            let (contents, dress) = together(all, plain)?;
            board.put(&contents, &dress, private || concealed)
        });
        let this = self.clone();
        cx.spawn(async move |_| {
            let count = put.await;
            this.put_there(count);
            count.is_some()
        })
    }

    /// It is our own doing, and nothing new.
    fn put_there(&self, count: Option<i64>) {
        if let Some(count) = count {
            self.seen.borrow_mut().count = count;
        }
    }

    /// Presses what pastes in the app the person was in, once that has its
    /// keyboard back. Nothing is pressed if another one came between.
    pub fn paste(self: &Rc<Self>, cx: &App) {
        let (this, was) = (self.clone(), (self.hands.in_front)());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(COMES_BACK).await;
            if (this.hands.in_front)() == was {
                (this.hands.paste)();
            }
        })
        .detach();
    }
}

fn own() -> String {
    zephium_host::launch::identifier().to_owned()
}

fn leave_out(history: &History) {
    board::keep_out_of_backups(&history.folder());
}

/// Whether this is where these words stood: a page writes its spaces and lines
/// otherwise than what was copied from it.
fn is_of(words: &str, spot: &Spot) -> bool {
    let bare = |text: &str| -> Vec<char> { text.chars().filter(|c| !c.is_whitespace()).collect() };
    let (words, there) = (bare(words), bare(&spot.text));
    !there.is_empty() && words.starts_with(&there)
}

fn read(
    clipboard: &Clipboard,
    expected: i64,
    app: Option<(String, String)>,
    page: Option<(String, String)>,
) -> Option<New> {
    // A private copy may have replaced the item since the foreground check.
    if clipboard.count() != expected {
        return None;
    }
    let copied = clipboard.read().ok()?;
    if clipboard.count() != expected {
        return None;
    }
    let app = match copied.app {
        Some(id) if app.as_ref().is_none_or(|(own, _)| *own != id) => {
            let name = board::named(&id);
            if name.is_empty() {
                app
            } else {
                Some((id, name))
            }
        }
        _ => app,
    };
    // The app in front didn't make a picture of the screen, nor what came from
    // another device.
    let elsewhere = copied.shot || copied.far;
    let (app, page) = if elsewhere { (None, None) } else { (app, page) };
    let page = match (copied.page, page) {
        (Some(url), Some(page)) if page.0 == url => Some(page),
        (Some(url), None) => Some((url, String::new())),
        (_, page) => page,
    };
    let small = match &copied.content {
        board::Content::Picture(bytes) => {
            zephium_system::look(bytes, SMALL, false).map(|looked| (looked.small, looked.sides))
        }
        _ => None,
    };
    Some(New {
        content: match copied.content {
            board::Content::Text(text) => Content::Text(text),
            board::Content::Picture(bytes) => Content::Picture(bytes),
            board::Content::Files(paths) => Content::Files(paths),
        },
        dress: copied
            .dress
            .into_iter()
            .map(|d| (d.kind, d.bytes))
            .collect(),
        small,
        app,
        page,
        spot: None,
        shot: copied.shot,
        far: copied.far,
    })
}

type Pieces = Vec<(Content, Vec<zephium_host::clipboard::Dress>)>;

fn together(mut all: Pieces, plain: bool) -> Option<(Vec<board::Content>, Vec<board::Dress>)> {
    let words = |content: &Content| match content {
        Content::Text(text) => Some(text.clone()),
        Content::Files(paths) if plain => Some(paths.join("\n")),
        _ => None,
    };
    if all.len() > 1 || plain {
        let texts: Option<Vec<String>> = all.iter().map(|(content, _)| words(content)).collect();
        if let Some(texts) = texts {
            let text = texts.join("\n");
            return Some((vec![board::Content::Text(text)], Vec::new()));
        }
    }
    let dress = if all.len() == 1 {
        std::mem::take(&mut all.first_mut()?.1)
    } else {
        Vec::new()
    };
    let dress = dress
        .into_iter()
        .map(|(kind, bytes)| board::Dress { kind, bytes });
    let contents = all.into_iter().map(|(content, _)| match content {
        Content::Text(text) => board::Content::Text(text),
        Content::Picture(bytes) => board::Content::Picture(bytes),
        Content::Files(paths) => board::Content::Files(paths),
    });
    Some((contents.collect(), dress.collect()))
}

/// What people call each kind, the first one as it is shown.
pub fn kinds(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Text => &["text", "words"],
        Kind::Link => &["link", "address", "url"],
        Kind::Colour => &["colour", "color"],
        Kind::Code => &["code", "snippet"],
        Kind::Table => &["table", "cells"],
        Kind::Picture => &["picture", "image", "photo"],
        Kind::Files => &["file", "folder", "document"],
        Kind::Secret => &["secret", "password", "key"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    thread_local! {
        static IN_FRONT: RefCell<&'static str> = const { RefCell::new("Pens") };
        static OURS: RefCell<Front> = RefCell::default();
    }

    fn hands() -> Hands {
        Hands {
            may_paste: || false,
            ask_to_paste: || panic!("the system was asked"),
            paste: || panic!("a key was pressed"),
            in_front: || {
                let name = IN_FRONT.with_borrow(|name| (*name).to_owned());
                Some((name.to_lowercase(), name))
            },
            untouched: || Duration::ZERO,
        }
    }

    fn clips(cx: &mut TestAppContext) -> (Rc<Clips>, Clipboard) {
        let board = Clipboard::made_up();
        let own = board.clone();
        let clips = cx.update(|cx| {
            let front = |_: &App| OURS.with_borrow(Clone::clone);
            let clips = Clips::new(board, History::passing(), hands(), front, cx);
            clips.share(cx);
            clips
        });
        (clips, own)
    }

    fn copy(board: &Clipboard, words: &str, cx: &TestAppContext) {
        board.put(&[board::Content::Text(words.into())], &[], false);
        rest(cx);
    }

    fn rest(cx: &TestAppContext) {
        for _ in 0..4 {
            cx.executor().advance_clock(OFTEN);
            cx.run_until_parked();
        }
    }

    async fn heads(clips: &Rc<Clips>, cx: &mut TestAppContext) -> Vec<String> {
        let list = cx.update(|cx| clips.list(cx)).await;
        list.iter().map(|entry| entry.head.clone()).collect()
    }

    #[gpui::test]
    async fn only_what_may_be_kept_is(cx: &mut TestAppContext) {
        let (clips, board) = clips(cx);
        copy(&board, "before they turned it on", cx);
        assert!(clips.watches.borrow().is_none());
        assert!(cx.update(|cx| clips.turn_on(7, cx)).await);
        rest(cx);
        copy(&board, "kept", cx);
        assert_eq!(heads(&clips, cx).await, ["kept"]);
        // A private window is in front, and was a moment ago.
        OURS.set(Front {
            ours: true,
            private: true,
            page: None,
        });
        rest(cx);
        copy(&board, "private", cx);
        board.put(&[board::Content::Text("private too".into())], &[], false);
        OURS.set(Front::default());
        rest(cx);
        assert_eq!(heads(&clips, cx).await, ["kept"]);
        rest(cx);
        let old = board.count();
        cx.update(|cx| clips.private_panel(true, cx));
        rest(cx);
        copy(&board, "panel selection", cx);
        assert!(read(&board, old, None, None).is_none());
        assert!(cx.update(|cx| clips.copy("panel answer".into(), cx)).await);
        cx.update(|cx| clips.private_panel(false, cx));
        rest(cx);
        assert_eq!(heads(&clips, cx).await, ["kept"]);
        // It came and went between two looks.
        cx.update(|cx| clips.private_window(cx));
        copy(&board, "between", cx);
        assert_eq!(heads(&clips, cx).await, ["kept"]);
        rest(cx);
        let pens = ("pens".to_owned(), "Pens".to_owned());
        clips.history.never_from(pens.clone(), true);
        copy(&board, "from an app that is left out", cx);
        assert_eq!(heads(&clips, cx).await, ["kept"]);
        clips.history.never_from(pens, false);
        assert!(cx.update(|cx| clips.turn_off(cx)).await);
        copy(&board, "after", cx);
        assert!(heads(&clips, cx).await.is_empty());
    }

    #[gpui::test]
    async fn several_come_out_in_their_order(cx: &mut TestAppContext) {
        let (clips, board) = clips(cx);
        cx.update(|cx| clips.turn_on(7, cx)).await;
        for words in ["one", "two", "three"] {
            copy(&board, words, cx);
        }
        let list = cx.update(|cx| clips.list(cx)).await;
        let ids = vec![list[2].id, list[0].id];
        assert!(cx.update(|cx| clips.take(ids, false, cx)).await);
        let there = board.read().unwrap().content;
        assert_eq!(there, board::Content::Text("one\nthree".into()));
        // What we put there ourselves is nothing new.
        rest(cx);
        assert_eq!(heads(&clips, cx).await, ["three", "two", "one"]);
    }

    /// Words from a page of ours know where they stood, and only then: not when
    /// the page says something else, and not when it was another page.
    #[gpui::test]
    async fn words_know_where_they_stood(cx: &mut TestAppContext) {
        let (clips, board) = clips(cx);
        cx.update(|cx| clips.turn_on(7, cx)).await;
        let page = "https://example.com/boots".to_owned();
        OURS.set(Front {
            ours: true,
            private: false,
            page: Some((page.clone(), "Boots".into())),
        });
        thread_local! {
            static SAYS: RefCell<Option<(String, String)>> = RefCell::default();
        }
        let clips = clips.with_spots(|_| {
            let (page, text) = SAYS.with_borrow(Clone::clone)?;
            let (send, says) = tokio::sync::oneshot::channel();
            let (before, after) = ("a pair of".into(), "for winter".into());
            let _ = send.send(Some(Spot {
                before,
                text,
                after,
            }));
            Some((page, says))
        });
        let mut knows = Vec::new();
        for (says, words) in [
            (
                Some((page.clone(), "warm boots, dry")),
                "warm boots,\n  dry",
            ),
            (Some((page.clone(), "something else")), "other boots"),
            (
                Some(("https://example.com/".into(), "red boots")),
                "red boots",
            ),
            (None, "no boots"),
        ] {
            SAYS.set(says.map(|(page, text): (String, &str)| (page, text.into())));
            copy(&board, words, cx);
            let list = cx.update(|cx| clips.list(cx)).await;
            assert_eq!(list[0].page.as_ref().unwrap().0, page);
            knows.push(list[0].spot.is_some());
        }
        OURS.set(Front::default());
        assert_eq!(knows, [true, false, false, false]);
    }

    /// What looked like a secret has the mark that other programs heed, alone
    /// and with others, and also after the person kept it.
    #[gpui::test]
    async fn a_secret_goes_back_with_a_mark(cx: &mut TestAppContext) {
        let (clips, board) = clips(cx);
        cx.update(|cx| clips.turn_on(7, cx)).await;
        copy(&board, "one", cx);
        copy(&board, "https://example.com/in?token=a8Kd03LmQ2", cx);
        let list = cx.update(|cx| clips.list(cx)).await;
        let (secret, one) = (list[0].id, list[1].id);
        assert_eq!(list[0].kind, Kind::Secret);
        for ids in [vec![secret], vec![one, secret]] {
            assert!(cx.update(|cx| clips.take(ids, false, cx)).await);
            assert_eq!(board.read(), Err(board::Left::Marked));
        }
        let kept = cx.update(|cx| clips.change(cx, move |all| all.keep_held(secret).is_some()));
        assert!(kept.await);
        let list = cx.update(|cx| clips.list(cx)).await;
        let link = list
            .iter()
            .find(|entry| entry.kind == Kind::Link)
            .unwrap()
            .id;
        assert!(cx.update(|cx| clips.take(vec![link], true, cx)).await);
        assert_eq!(board.read(), Err(board::Left::Marked));
        assert!(cx.update(|cx| clips.take(vec![one], false, cx)).await);
        assert!(board.read().is_ok());
    }
}
