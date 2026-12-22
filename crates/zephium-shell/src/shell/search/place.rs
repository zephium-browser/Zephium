//! Where everything of the column stands, and how it gets there: what has to
//! move slides, and what is new comes in where it stays.

use super::*;
use gpui::App;
use zephium_canvas::model::search::{
    self as model, Group, Line, SheetPlace, SheetPlan, LIST, WIDE,
};
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::{
    ClipRow, Facts, Foot, Head, Jump, PageRow, Scale, Shelf, Short, Still,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, ActiveLook};

/// How wide the page last opened from a search is beside its list, in a
/// window with little room, and the least and most it is high.
const PAGE: f32 = 840.;
const PAGE_HIGH: (f32, f32) = (560., 1100.);
/// What is seen over it: the end of what lies before.
const OVER: f32 = 64.;
/// One of the others, and each of them once their search is folded.
const SEAT: Point = Point::new(112., 84.);
const SEAT_GAP: f32 = 8.;
/// More than these lie on the last one.
const SEATS: usize = 3;
/// How far the plain ground reaches beyond the words.
const CLEAR: f32 = 48.;
/// The line that stands for the days before.
const EARLIER: f32 = 32.;

/// What stands beside the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beside {
    Offers,
    Clips,
    Asks,
}

impl Beside {
    pub fn name(self) -> &'static str {
        match self {
            Self::Offers => "Prices",
            Self::Clips => "Videos",
            Self::Asks => "People ask",
        }
    }
    fn most(self) -> usize {
        match self {
            Self::Offers => 5,
            Self::Clips => 3,
            Self::Asks => 4,
        }
    }
    fn all(sheet: &Sheet) -> Vec<(Self, usize)> {
        // What others ask of a thing says nothing about it.
        let asks = if sheet.is_thing() {
            0
        } else {
            sheet.asks.len()
        };
        [
            (Self::Offers, sheet.offers.len()),
            (Self::Clips, sheet.clips.len()),
            (Self::Asks, asks),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| (kind, count.min(kind.most())))
        .collect()
    }
}

/// What stands under the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Below {
    More(usize),
    Fewer,
    Again,
    Engine,
    Deeper,
}

/// A search that is folded, as it lies in the column.
pub(super) struct Folded {
    /// Which of the trail.
    pub at: usize,
    /// The first search about the same thing, which it lies under.
    pub follows: Option<usize>,
    pub rect: Rect,
}

struct Glide {
    at: Instant,
    from: HashMap<u64, Rect>,
}

/// Everything here is measured from the column's corner.
#[derive(Default)]
pub(super) struct Laid {
    pub folded: Vec<Folded>,
    /// The line for the days before, and how many searches it stands for.
    pub earlier: Option<(Rect, usize)>,
    /// The open search: its corner and what stands around that.
    pub open: Option<(Point, SheetPlace)>,
    pub sides: Vec<(Beside, usize)>,
    pub below: Vec<Below>,
    pub spots: Arc<[(Spot, u64, Rect)]>,
    /// Where the cards of the searches and the pages opened from them lie.
    seats: Vec<(CardId, Rect)>,
    /// The page beside the list, and the result that leads to it.
    pub main: Option<(CardId, u64)>,
    height: f32,
    glide: Option<Glide>,
}

impl Laid {
    pub(super) fn moving(&self) -> bool {
        self.glide
            .as_ref()
            .is_some_and(|g| g.at.elapsed() < motion::lead())
    }
}

/// What one of the searches is called for good, so its line can be followed
/// from where it was.
fn row_key(row: &Row) -> u64 {
    // Its card comes a moment after it.
    key("search") ^ key(&row.search.query) ^ (row.time as u64)
}

/// The room beside the column, where the hours stand.
fn around() -> f32 {
    zephium_ui::parts::found::MARGIN + model::PAD
}

fn within(corner: Point, r: Rect) -> Rect {
    r.translated(corner)
}

impl SearchLayer {
    pub(super) fn wall(&self) -> Option<&'static str> {
        use zephium_search::Wall;
        let State::Failed(Error::Wall(wall)) = self.now.as_ref()?.state else {
            return None;
        };
        Some(match wall {
            Wall::Challenge => "Your search engine needs to check that you’re human.",
            Wall::Consent => "Your search engine needs your consent before showing results.",
            Wall::LoginRequired => "Your search engine asks you to sign in.",
            Wall::Denied => "Your search engine blocked this search.",
            Wall::Unreadable => "Zephium couldn’t read the results. You can open them directly.",
            Wall::NoResults => return None,
        })
    }

    /// What a search says of itself while there is nothing to see.
    fn state(&self) -> &'static str {
        let Some(now) = &self.now else { return "" };
        if let Some(wall) = self.wall() {
            return wall;
        }
        match now.state {
            _ if now.shown.is_some() => "",
            State::Queued => "Waiting for another search to finish…",
            State::Slow => "This takes longer than usual…",
            State::Looking => "Looking…",
            _ if now.found() => "Looking…",
            State::Failed(Error::Offline) => "You’re offline. Connect and search again.",
            State::Failed(Error::Invalid) => "These words can’t be searched. Try fewer.",
            State::Failed(_) => "The search didn’t go through.",
            State::Done => "Nothing found for these words. Try fewer, or other ones.",
        }
    }

    /// Everything it found is there to be seen.
    pub(super) fn sheet(&self) -> Option<&Arc<Sheet>> {
        let now = self.now.as_ref()?;
        now.shown.map(|_| &now.row.sheet)
    }

    pub(super) fn head(&self, shelf: Shelf, scale: Scale) -> Option<Head> {
        let now = self.now.as_ref()?;
        let state = self.state().into();
        let Some(sheet) = self.sheet() else {
            return Some(Head {
                name: now.row.name(),
                grand: false,
                about: SharedString::default(),
                said: None,
                meanings: Vec::new(),
                state,
                time: now.row.time(),
                shelf,
                scale,
            });
        };
        let (said, meanings, note) = match &sheet.said {
            Some(said) => (
                (!said.said.is_empty())
                    .then(|| (said.asked.clone().into(), said.said.clone().into())),
                said.meanings.iter().map(|m| m.clone().into()).collect(),
                said.note.clone(),
            ),
            None => (None, Vec::new(), String::new()),
        };
        let about = sheet.about.clone().filter(|a| !a.is_empty());
        Some(Head {
            name: now.row.name(),
            grand: sheet.is_thing(),
            about: about.unwrap_or(note).into(),
            said,
            meanings,
            state,
            time: now.row.time(),
            shelf,
            scale,
        })
    }

    pub(super) fn facts(&self, scale: Scale) -> Option<Facts> {
        let facts = &self.sheet()?.facts;
        (!facts.is_empty()).then(|| Facts {
            facts: facts
                .iter()
                .map(|(name, value)| (name.clone().into(), value.clone().into()))
                .collect(),
            scale,
        })
    }

    /// How many pages stand there now.
    fn pages_shown(&self, sheet: &Sheet) -> usize {
        if self.now.as_ref().is_some_and(|n| n.more) {
            sheet.pages.len()
        } else {
            sheet.first_pages()
        }
    }

    fn below(&self) -> Vec<Below> {
        let Some(now) = &self.now else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(sheet) = self.sheet() {
            let hidden = sheet.pages.len() - self.pages_shown(sheet);
            if hidden > 0 {
                out.push(Below::More(hidden));
            } else if now.more && sheet.pages.len() > sheet.first_pages() {
                out.push(Below::Fewer);
            }
        } else if matches!(now.state, State::Failed(_)) && self.wall().is_none() {
            out.push(Below::Again);
        }
        if !now.looking() && self.engine_page().is_some() {
            out.push(Below::Engine);
        }
        if self.can_deepen() {
            out.push(Below::Deeper);
        }
        out
    }

    pub(super) fn foot(&self, below: Below, shelf: Shelf, scale: Scale) -> Foot {
        let sheet = self.sheet();
        let answered = sheet.is_some_and(|s| s.first_pages() == 0 && !s.pages.is_empty());
        let mut mark = None;
        let (words, sign) = match below {
            Below::More(1) if answered => ("1 page".to_owned(), Some(Sign::Down)),
            Below::More(n) if answered => (format!("{n} pages"), Some(Sign::Down)),
            Below::More(n) => (format!("{n} more"), Some(Sign::Down)),
            Below::Fewer => ("Fewer".to_owned(), Some(Sign::Up)),
            Below::Again => ("Try again".to_owned(), Some(Sign::Reload)),
            Below::Deeper => ("Look deeper".to_owned(), Some(Sign::Search)),
            Below::Engine => {
                let engine = self.subject().and_then(|s| s.engine());
                mark = self
                    .engine_page()
                    .and_then(|page| self.site_icon(&page, None));
                let name = engine.map_or("The search page", |e| e.name());
                (
                    if self.wall().is_some() {
                        format!("Open {name}")
                    } else {
                        name.to_owned()
                    },
                    mark.is_none().then_some(Sign::Outside),
                )
            }
        };
        Foot {
            words: words.into(),
            sign,
            mark,
            shelf,
            scale,
        }
    }

    pub(super) fn page_row(
        &self,
        i: usize,
        page: &zephium_search::Page,
        icon: Option<Arc<RenderImage>>,
        picture: Still,
        shelf: Shelf,
        scale: Scale,
    ) -> PageRow {
        let site = match &page.by {
            Some(by) if !by.is_empty() => format!("{}, {by}", page.site),
            _ => page.site.clone(),
        };
        // Under the name of a thing, what tells its pages apart is the site.
        let of_name = |now: &Now| zephium_search::same(&page.title, &now.row.name());
        let (title, site, words) = if !site.is_empty() && self.now.as_ref().is_some_and(of_name) {
            let words = page.text.as_ref().unwrap_or(&page.title);
            (site, String::new(), words.clone())
        } else {
            (
                page.title.clone(),
                site,
                page.text.clone().unwrap_or_default(),
            )
        };
        PageRow {
            first: i == 0 && !(site.is_empty() && page.site.is_empty()),
            title: title.into(),
            site: site.into(),
            aside: page.when.clone().unwrap_or_default().into(),
            price: page.price.clone().unwrap_or_default().into(),
            words: words.into(),
            icon,
            picture,
            slim_from: self.is_beside().then_some(LIST),
            shelf,
            scale,
        }
    }

    /// A page lies open beside the list.
    fn is_beside(&self) -> bool {
        let open = self.laid.open.as_ref();
        open.is_some_and(|(_, place)| place.beside.size.y > 0.)
    }

    /// The page beside the list is laid out for its place there, and not made
    /// smaller.
    pub fn seated(&self) -> Option<(CardId, f32)> {
        let (card, _) = self.laid.main?;
        self.is_beside().then(|| (card, self.page_size().x))
    }

    /// The size of a page beside the list, so that both fill the window and
    /// can be read.
    fn page_size(&self) -> Point {
        let (around, room) = (around() + model::SLIM + model::BESIDE, self.room);
        let zoom = (room.x / (around + PAGE)).clamp(0.8, 1.);
        let air = f32::from(zephium_ui::tokens::space::s24());
        Point::new(
            (room.x / zoom - around).max(PAGE_HIGH.0),
            ((room.y - air) / zoom - OVER).clamp(PAGE_HIGH.0, PAGE_HIGH.1),
        )
    }

    pub(super) fn clip_row(
        clip: &zephium_search::Clip,
        picture: Still,
        shelf: Shelf,
        scale: Scale,
    ) -> ClipRow {
        ClipRow {
            title: clip.title.clone().into(),
            by: [Some(&clip.by), clip.when.as_ref()]
                .into_iter()
                .flatten()
                .filter(|w| !w.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join("  ·  ")
                .into(),
            length: clip.length.clone().unwrap_or_default().into(),
            picture,
            shelf,
            scale,
        }
    }

    pub(super) fn short(
        sheet: &Sheet,
        kind: Beside,
        i: usize,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Short> {
        let (words, end) = match kind {
            Beside::Asks => (sheet.asks.get(i)?.clone(), String::new()),
            Beside::Offers => {
                let offer = sheet.offers.get(i)?;
                (offer.shop.clone(), offer.price.clone())
            }
            Beside::Clips => return None,
        };
        Some(Short {
            words: words.into(),
            end: end.into(),
            shelf,
            scale,
        })
    }

    /// The pictures that are there to be shown, by their place in the sheet.
    pub(super) fn shots(&self) -> Vec<usize> {
        self.sheet().map_or_else(Vec::new, |sheet| {
            let there = |i: &usize| self.reads.still(&sheet.shots[*i].picture.url).is_some();
            (0..sheet.shots.len()).filter(there).collect()
        })
    }

    fn plan(&self, beside: bool, cx: &App) -> SheetPlan {
        let (one, still) = (Scale(1.), Shelf::default());
        let wide = if self.narrow { LIST } else { WIDE };
        let mut plan = SheetPlan {
            narrow: self.narrow,
            name: self
                .head(still, one)
                .map_or(0., |head| head.height(wide, cx)),
            foot: self
                .laid
                .below
                .iter()
                .map(|below| self.foot(*below, still, one).width(cx))
                .collect(),
            ..SheetPlan::default()
        };
        if beside {
            plan.beside = self.page_size();
        }
        let Some(sheet) = self.sheet() else {
            return plan;
        };
        if !sheet.facts.is_empty() {
            plan.facts = Facts::HEIGHT;
        }
        let icon = |url| self.reads.still(url);
        plan.shots = self
            .shots()
            .into_iter()
            .filter_map(|i| icon(&sheet.shots[i].picture.url))
            .map(|image| crate::media::aspect(&image))
            .collect();
        plan.wall = self
            .now
            .as_ref()
            .is_some_and(|n| n.row.search.mode == Mode::Pictures);
        plan.own = sheet.official;
        plan.jumps = sheet
            .jumps
            .iter()
            .map(|j| Jump::width(&j.name, cx))
            .collect();
        plan.pages = sheet.pages[..self.pages_shown(sheet)]
            .iter()
            .enumerate()
            .map(|(i, page)| {
                let picture = self.picture(page.picture.as_ref());
                self.page_row(i, page, None, picture, still, one)
                    .height(LIST, cx)
            })
            .collect();
        plan.side = self
            .laid
            .sides
            .iter()
            .map(|(kind, count)| Group {
                rows: (0..*count)
                    .filter_map(|i| match kind {
                        Beside::Clips => {
                            let clip = sheet.clips.get(i)?;
                            let picture = self.picture(clip.picture.as_ref());
                            Some(Self::clip_row(clip, picture, still, one).height(model::SIDE, cx))
                        }
                        _ => {
                            Some(Self::short(sheet, *kind, i, still, one)?.height(model::SIDE, cx))
                        }
                    })
                    .collect(),
            })
            .collect();
        plan
    }

    /// The words of the search that others lie under.
    pub(super) fn query_of(&self, first: usize) -> Option<&str> {
        let row = match self.trail.get(first) {
            Some(row) => row,
            None => &self.now.as_ref()?.row,
        };
        Some(&row.search.query)
    }

    /// Every search in the order it lies in, each with the first one about
    /// the same thing. The open one is numbered after the trail.
    fn in_order(&self) -> Vec<(usize, Option<usize>)> {
        let open = self.trail.len();
        let mut all: Vec<(i64, usize, &Row)> = self
            .trail
            .iter()
            .enumerate()
            .map(|(i, row)| (row.time, i, row))
            .collect();
        if let Some(now) = &self.now {
            all.push((now.row.time, open, &now.row));
        }
        all.sort_by_key(|(time, i, _)| (*time, *i));
        let run = |i: usize| i == open && self.now.as_ref().is_some_and(|n| n.run);
        let mut groups: Vec<(&Row, Vec<usize>)> = Vec::new();
        for (_, i, row) in all {
            let kin = groups.iter_mut().find(|(first, _)| {
                !run(i)
                    && first.search.mode == row.search.mode
                    && zephium_search::alike(&first.search.query, &row.search.query)
            });
            match kin {
                Some((_, rows)) => rows.push(i),
                None => groups.push((row, vec![i])),
            }
        }
        groups
            .into_iter()
            .flat_map(|(_, rows)| {
                let first = rows[0];
                rows.into_iter()
                    .map(move |i| (i, (i != first).then_some(first)))
            })
            .collect()
    }

    /// Lays everything out for what is known now. Whatever was there before
    /// and stands elsewhere slides.
    pub(super) fn lay(&mut self, cx: &mut Context<Self>) {
        let before = self.here();
        self.lay_from(before, cx);
    }

    pub(super) fn lay_from(&mut self, before: HashMap<u64, Rect>, cx: &mut Context<Self>) {
        let open_at = self.trail.len();
        let today = rows::today();
        let width = if self.narrow { LIST } else { WIDE };
        // An answer stands alone until its pages are asked for.
        let more = self.now.as_ref().is_some_and(|n| n.more);
        let sheet = self.sheet().filter(|s| more || s.first_pages() > 0);
        self.laid.sides = sheet.map_or_else(Vec::new, |sheet| Beside::all(sheet));
        self.laid.below = self.below();
        let main = self
            .now
            .as_ref()
            .filter(|_| !self.narrow)
            .and_then(|n| {
                let pages = || self.opened_from(&n.row).filter(|p| !p.placed);
                let front = pages().find(|p| Some(p.card) == self.front);
                front.or_else(|| pages().next())
            })
            .map(|p| (p.card, p.key));
        self.laid.main = main;
        let main = main.map(|(card, _)| card);
        let mut place = self
            .now
            .as_ref()
            .map(|_| model::sheet(&self.plan(main.is_some(), cx)));
        let others: Vec<CardId> = self.now.as_ref().map_or_else(Vec::new, |now| {
            let pages = self.opened_from(&now.row).filter(|p| !p.placed);
            pages.map(|p| p.card).filter(|c| Some(*c) != main).collect()
        });
        // The other pages lie under it, small.
        let under = place.as_mut().map_or(Point::default(), |place| {
            let under = match main {
                Some(_) => Point::new(place.beside.origin.x, place.beside.end().y + 2. * SEAT_GAP),
                None => Point::new(0., place.size.y + 2. * SEAT_GAP),
            };
            if !others.is_empty() {
                place.size.y = place.size.y.max(under.y + SEAT.y);
            }
            under
        });

        // What was only looked at on an earlier day shares one line. What
        // was opened then still lies there.
        let order = self.in_order();
        let old = |i: usize| {
            self.trail
                .get(i)
                .is_some_and(|row| row.is_before(today) && !self.has_opened(row))
        };
        let hidden: HashSet<usize> = order
            .iter()
            .filter(|(i, _)| {
                // Nothing that something newer lies under.
                old(*i)
                    && order
                        .iter()
                        .all(|(other, first)| *first != Some(*i) || old(*other))
            })
            .map(|(i, _)| *i)
            .collect();
        let count = hidden.len();
        let shown: Vec<(usize, Option<usize>)> = order
            .into_iter()
            .filter(|(i, _)| self.earlier || !hidden.contains(i))
            .collect();
        let mut lines = Vec::new();
        if count > 0 {
            lines.push(Line {
                height: EARLIER,
                open: false,
                follows: false,
            });
        }
        for &(i, follows) in &shown {
            let height = if i == open_at {
                place.as_ref().map_or(0., |p| p.size.y)
            } else {
                self.strip(i, follows, Scale(1.))
                    .map_or(0., |strip| strip.height())
            };
            lines.push(Line {
                height,
                open: i == open_at,
                follows: follows.is_some(),
            });
        }
        let taken: Vec<Rect> = self
            .taken
            .iter()
            .map(|r| r.translated(Point::default() - self.origin))
            .collect();
        let mut tops = model::stack(&lines, width, &taken).into_iter();
        self.laid.earlier = (count > 0).then(|| {
            let top = tops.next().unwrap_or_default();
            (Rect::new(-model::PAD, top, 320., EARLIER), count)
        });
        self.laid.folded.clear();
        self.laid.open = None;
        self.laid.seats.clear();
        let mut heights = lines[usize::from(count > 0)..].iter().map(|l| l.height);
        for (i, follows) in shown {
            let top = tops.next().unwrap_or_default();
            let height = heights.next().unwrap_or_default();
            if i == open_at {
                if let Some(place) = place.clone() {
                    self.laid.open = Some((Point::new(0., top), place));
                }
                continue;
            }
            let rect = Rect::new(-model::PAD, top, width + 2. * model::PAD, height);
            // On the side where they lay open.
            let left = width - self.seats_width();
            let seats: Vec<CardId> = self
                .opened_from(&self.trail[i])
                .filter(|p| !p.placed)
                .map(|p| p.card)
                .collect();
            for (n, card) in seats.into_iter().enumerate() {
                let x = left + (SEAT.x + SEAT_GAP) * n.min(SEATS - 1) as f32;
                let y = top + (height - SEAT.y) / 2.;
                self.laid
                    .seats
                    .push((card, Rect::new(x, y, SEAT.x, SEAT.y)));
            }
            self.laid.folded.push(Folded {
                at: i,
                follows,
                rect,
            });
        }
        if let Some((corner, place)) = &self.laid.open {
            let main = main.map(|main| (main, within(*corner, place.beside)));
            let small = others.into_iter().enumerate().map(|(n, card)| {
                let x = under.x + (SEAT.x + SEAT_GAP) * n as f32;
                (card, within(*corner, Rect::new(x, under.y, SEAT.x, SEAT.y)))
            });
            self.laid.seats.extend(main.into_iter().chain(small));
        }
        self.seat_searches();
        let at = |r: &Rect| r.end().y;
        self.laid.height = self
            .laid
            .folded
            .iter()
            .map(|f| at(&f.rect))
            .chain(
                self.laid
                    .open
                    .iter()
                    .map(|(corner, place)| corner.y + place.size.y),
            )
            .chain(self.laid.earlier.iter().map(|(r, _)| at(r)))
            .fold(0., f32::max);
        self.name_spots();
        let there: HashMap<u64, Rect> = self
            .laid
            .spots
            .iter()
            .map(|(_, id, rect)| (*id, *rect))
            .collect();
        let moved = before
            .iter()
            .any(|(id, from)| there.get(id).is_some_and(|to| to != from));
        if moved && !cx.look().reduce_motion {
            self.laid.glide = Some(Glide {
                at: Instant::now(),
                from: before,
            });
        }
        cx.emit(LaidOut);
        cx.notify();
    }

    /// The cards of the searches lie where their lines are.
    fn seat_searches(&mut self) {
        let folded = self.laid.folded.iter().map(|f| (&self.trail[f.at], f.rect));
        let open = self.laid.open.iter().zip(&self.now);
        let open = open.map(|((corner, place), now)| {
            let all = Rect::new(0., 0., place.size.x, place.size.y);
            (&now.row, within(*corner, all))
        });
        let shown: Vec<(CardId, Rect)> = folded
            .chain(open)
            .flat_map(|(row, r)| row.cards.iter().map(move |card| (*card, r)))
            .collect();
        let line = self.laid.earlier.map(|(r, _)| r).into_iter();
        let hidden = line.flat_map(|r| {
            let cards = self.trail.iter().flat_map(|row| &row.cards);
            let there = |card: &CardId| shown.iter().any(|(c, _)| c == card);
            let away = cards.filter(move |c| !there(c));
            away.map(move |c| (*c, r)).collect::<Vec<_>>()
        });
        let hidden: Vec<(CardId, Rect)> = hidden.collect();
        self.laid.seats.extend(shown);
        self.laid.seats.extend(hidden);
    }

    /// How much of the end of a folded search its pages take.
    pub(super) fn seats_width(&self) -> f32 {
        if self.narrow {
            SEATS as f32 * (SEAT.x + SEAT_GAP) - SEAT_GAP
        } else {
            WIDE - LIST - model::BESIDE
        }
    }

    /// Where the ground of the canvas is plain, so that nothing stands between
    /// the letters.
    pub(in crate::shell) fn clearing(&self) -> Option<Rect> {
        let width = if self.narrow { LIST } else { WIDE };
        let margin = around();
        let all = Rect::new(-margin, 0., margin + width + model::PAD, self.laid.height);
        self.is_shown()
            .then(|| self.world(all.expand(Point::new(CLEAR, CLEAR))))
    }

    /// Where each search and each page opened from one is on the canvas.
    pub(in crate::shell) fn seats(&self) -> Vec<(CardId, Rect)> {
        self.laid
            .seats
            .iter()
            .map(|(card, r)| (*card, self.world(*r)))
            .collect()
    }

    fn name_spots(&mut self) {
        let mut out: Vec<(Spot, u64, Rect)> = Vec::new();
        // Two searches number what they found alike.
        let open = self.now.as_ref().map_or(0, |now| row_key(&now.row));
        let salted =
            |kind: &str, id: &str| open.rotate_left(21) ^ key(kind) ^ key(id).rotate_left(7);
        if let Some((rect, _)) = self.laid.earlier {
            out.push((Spot::Past(self.trail.len()), key("earlier"), rect));
        }
        for folded in &self.laid.folded {
            let row = &self.trail[folded.at];
            out.push((Spot::Past(folded.at), row_key(row), folded.rect));
        }
        if let (Some((corner, place)), Some(now)) = (&self.laid.open, &self.now) {
            let here = |r: &Rect| within(*corner, *r);
            let sheet = &now.row.sheet;
            out.push((Spot::Name, row_key(&now.row), here(&place.name)));
            for ((n, i), r) in self.shots().into_iter().enumerate().zip(&place.shots) {
                out.push((Spot::Shot(n), salted("shot", &sheet.shots[i].id), here(r)));
            }
            for (i, (page, r)) in sheet.pages.iter().zip(&place.pages).enumerate() {
                out.push((Spot::Page(i), salted("page", &page.id), here(r)));
            }
            for (i, (jump, r)) in sheet.jumps.iter().zip(&place.jumps).enumerate() {
                out.push((Spot::Jump(i), salted("jump", &jump.id), here(r)));
            }
            for (g, ((kind, _), (_, rows))) in self.laid.sides.iter().zip(&place.side).enumerate() {
                for (i, r) in rows.iter().enumerate() {
                    let id = match kind {
                        Beside::Offers => &sheet.offers[i].id,
                        Beside::Clips => &sheet.clips[i].id,
                        Beside::Asks => &sheet.asks[i],
                    };
                    out.push((Spot::Side(g, i), salted(kind.name(), id), here(r)));
                }
            }
            for (i, (below, r)) in self.laid.below.iter().zip(&place.foot).enumerate() {
                let name = match below {
                    // The same place takes them back.
                    Below::More(_) | Below::Fewer => "more",
                    Below::Again => "again",
                    Below::Engine => "engine",
                    Below::Deeper => "deeper",
                };
                out.push((Spot::Foot(i), salted("foot", name), here(r)));
            }
        }
        self.laid.spots = out.into();
    }

    pub(super) fn here(&self) -> HashMap<u64, Rect> {
        self.laid
            .spots
            .iter()
            .map(|(_, id, rect)| (*id, self.gliding(*id, *rect)))
            .collect()
    }

    /// Where something is now, from the column's corner.
    pub(super) fn gliding(&self, key: u64, to: Rect) -> Rect {
        let Some((glide, from)) = self
            .laid
            .glide
            .as_ref()
            .and_then(|g| Some((g, g.from.get(&key)?)))
        else {
            return to;
        };
        let t = arrival(
            glide.at.elapsed().as_secs_f32() / motion::lead().as_secs_f32(),
            0.,
        );
        Rect {
            origin: from.origin.lerp(to.origin, t),
            size: from.size.lerp(to.size, t),
        }
    }

    /// Where something is once everything lies still.
    pub(super) fn rect(&self, spot: Spot) -> Option<Rect> {
        let mut spots = self.laid.spots.iter();
        spots.find(|(s, ..)| *s == spot).map(|(_, _, r)| *r)
    }

    pub(super) fn is_there(&self, spot: Spot, id: u64) -> bool {
        self.laid
            .spots
            .iter()
            .any(|(s, i, _)| (*s, *i) == (spot, id))
    }

    /// Whether something still glides. Forgets where it came from once it is
    /// there.
    pub(super) fn glides(&mut self) -> bool {
        let moving = self.laid.moving();
        if !moving {
            self.laid.glide = None;
        }
        moving
    }

    /// The same place on the canvas.
    pub(super) fn world(&self, rect: Rect) -> Rect {
        rect.translated(self.origin)
    }

    /// The part of the canvas the column covers.
    pub fn bounds(&self) -> Option<Rect> {
        let width = if self.narrow { LIST } else { WIDE };
        self.is_shown()
            .then(|| self.world(Rect::new(0., 0., width, self.laid.height)))
    }

    /// Every part of the canvas a search stands on.
    pub fn taken(&self) -> Vec<Rect> {
        let open = self.laid.open.iter();
        let open = open.map(|(corner, place)| {
            let all = Rect::new(0., 0., place.size.x, place.size.y);
            within(*corner, all.union(place.beside))
        });
        let folded = self.laid.folded.iter().map(|f| f.rect);
        let all = open.chain(folded).chain(self.laid.earlier.map(|(r, _)| r));
        all.map(|r| self.world(r)).collect()
    }

    /// An arrival only counts once the result has actually been drawn.
    pub(in crate::shell) fn unseen(&self) -> bool {
        self.now.is_some() && self.card().is_none_or(|id| !self.presented.contains(&id))
    }

    pub(super) fn open_in(&self, view: Rect) -> bool {
        self.open_bounds()
            .is_some_and(|r| view.overlaps(Rect::new(r.origin.x, r.origin.y, 1., 1.)))
    }

    /// The search that is open, with the page beside it.
    pub(in crate::shell) fn open_bounds(&self) -> Option<Rect> {
        let (corner, place) = self.laid.open.as_ref()?;
        let mut size = place.size;
        if place.beside.size.y > 0. {
            size.x = size.x.max(place.beside.end().x);
        }
        Some(self.world(Rect::new(corner.x, corner.y, size.x, size.y)))
    }

    /// What is looked at when a search opens: all of its width, and the line
    /// before it, so it is clear that the last search is still there. With a
    /// page beside it, the list and the page.
    pub fn first_view(&self) -> Option<Rect> {
        let open = self.open_bounds()?;
        if let Some((_, place)) = self.laid.open.as_ref().filter(|_| self.is_beside()) {
            let top = place.beside.origin.y - OVER;
            let width = around() + place.beside.end().x;
            let height = place.beside.size.y + OVER;
            let corner = open.origin + Point::new(-around(), top);
            return Some(Rect::new(corner.x, corner.y, width, height));
        }
        let top = open.origin.y - self.origin.y;
        let line = self
            .laid
            .folded
            .iter()
            .map(|f| f.rect)
            .filter(|r| r.end().y <= top)
            .map(|r| r.origin.y)
            .reduce(f32::max);
        let air = f32::from(zephium_ui::tokens::space::s12());
        let over = Point::new(
            around() + air,
            line.map_or(0., |line| (top - line).min(80.)),
        );
        Some(Rect {
            origin: open.origin - over,
            size: open.size + over + Point::new(air, 0.),
        })
    }

    pub fn slot_of(&self, wanted: u64) -> Option<Rect> {
        let spots = self.laid.spots.iter();
        let mut spots = spots.filter(|(spot, ..)| self.thing(*spot).is_some_and(|t| t.0 == wanted));
        spots.next().map(|(_, _, r)| self.world(*r))
    }
}
