//! How an answer comes. What was asked stands first, where the answer will be
//! said. Under it the search branches out: a line for each thing that is
//! looked for, the pages on it as they are read, and under each what is taken
//! from it. Once the answer stands, the pages go to its foot.

use gpui::Focusable as _;
use gpui_component::input::{Input, InputEvent};
use zephium_ui::parts::answer::Scale;
use zephium_ui::parts::card;
use zephium_ui::parts::found::{cables, say, Cable, PageSeen, Still, Taken, Whose};
use zephium_ui::tokens::{line, radius, size};

use super::foot::Go;
use super::*;
use crate::shell::creature;

/// A question longer than this is set smaller.
const LONG: usize = 140;
/// The trunk goes down from the middle of who reads, and what hangs on it
/// stands this far in.
const TRUNK: f32 = 12.;
const IN: f32 = 32.;
/// How far down the trunk parts, and the middle of the first name under that.
const PARTS: f32 = 14.;
const NAMED: f32 = 24.;
/// Under a page, and after what was taken from it.
const UNDER: f32 = 8.;
const NEXT: f32 = 16.;
/// How many pages stand under the first of a line, and what is said of each.
const MORE: usize = 3;
const FIRST_LINES: usize = 3;
const LINES: usize = 2;
/// How wide the line is in which they answer.
const REPLY: f32 = 420.;

/// What is looked for in one place: its name, its pages, and how many more
/// there are.
#[derive(Debug, PartialEq)]
struct Lane {
    name: SharedString,
    pages: Vec<usize>,
    more: usize,
}

/// The search as it branches out, kept between frames.
#[derive(Default)]
pub(in crate::shell::answer) struct Reads {
    /// The pages in the order they came up, so that none takes another's
    /// place.
    order: Vec<String>,
    /// Where each stands in it: from, to, since.
    slots: HashMap<u64, (Rect, Rect, Instant)>,
    /// It is seen now, or since when it no longer is.
    on: bool,
    left: Option<Instant>,
    /// Pages of it that went to the foot, which are not seen to go twice.
    pub(super) went: HashSet<u64>,
    /// The pages that are open on the canvas, and where the way to the answer
    /// has a place for each.
    open: Vec<(CardId, u64)>,
    seats: Vec<(CardId, Rect)>,
    /// Those of them with nothing on them yet.
    unread: HashSet<CardId>,
    turned: bool,
    /// Those that lie there, so that nothing is drawn over them.
    seated: HashSet<CardId>,
}

/// Pages that are open found their places in what is read.
pub(in crate::shell) struct Seats;
impl EventEmitter<Seats> for AnswerLayer {}

impl Reads {
    pub fn note(&mut self, q: &QuestionCard) {
        for hit in q.hits.iter().filter(|h| h.fate != Fate::Failed) {
            if !self.order.iter().any(|id| *id == hit.id()) {
                self.order.push(hit.id());
            }
        }
        // The page it is at leads its line, and changes places with the one
        // that led it until now. Nothing else moves.
        let Some(now) = (q.hits.iter()).find(|h| h.card.is_some() && h.card == q.shows) else {
            return;
        };
        let of = |id: &String| {
            let mut line = (q.hits.iter())
                .filter(|h| q.threads.len() <= 1 || h.thread == now.thread)
                .filter(|h| h.card.is_some() && h.fate != Fate::Failed);
            line.any(|h| h.id() == *id)
        };
        let leads = self.order.iter().position(of);
        let at = self.order.iter().position(|id| *id == now.id());
        if let (Some(leads), Some(at)) = (leads, at) {
            self.order.swap(leads, at);
        }
    }

    pub fn moving(&self) -> bool {
        let goes = |since: &Instant| since.elapsed() < motion::open();
        self.slots.values().any(|s| goes(&s.2)) || self.left.as_ref().is_some_and(goes)
    }

    /// Where the thing is, on its way to `to`.
    fn slot(&mut self, key: u64, to: Rect, still: bool) -> Rect {
        let now = Instant::now();
        let slot = self
            .slots
            .entry(key)
            .or_insert((to, to, now - motion::open()));
        if slot.1 != to {
            *slot = (between(slot), to, now);
        }
        if still {
            slot.0 = to;
        }
        between(slot)
    }
}

fn between((from, to, since): &(Rect, Rect, Instant)) -> Rect {
    let part = eased(*since);
    let mid = |a: Point, b: Point| a + (b - a).scaled(part);
    Rect {
        origin: mid(from.origin, to.origin),
        size: mid(from.size, to.size),
    }
}

/// What a run looks for, by the thing it is about: searches that set out from
/// the same name belong together. Says each thing once, and which of them
/// each search is for. `named` tells whether a word is a name at all: many
/// headings begin with "What".
pub(in crate::shell) fn subjects(
    asked: &[SharedString],
    named: impl Fn(&str) -> bool,
) -> (Vec<SharedString>, Vec<usize>) {
    let first = |s: &str| {
        let word = s.split_whitespace().next().unwrap_or_default();
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.chars()
            .next()
            .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit())
            .then_some(word)
            .filter(|w| named(w))
            .map(str::to_lowercase)
    };
    let firsts: Vec<_> = asked.iter().map(|s| first(s)).collect();
    let all = |w: &Option<String>| w.is_some() && firsts.iter().all(|f| f == w);
    let mut names: Vec<SharedString> = Vec::new();
    let mut known: Vec<Option<&String>> = Vec::new();
    let mut of = Vec::new();
    for (i, (name, word)) in asked.iter().zip(&firsts).enumerate() {
        let same = |w: &&String| firsts.iter().filter(|f| f.as_ref() == Some(w)).count() > 1;
        let shared = word.as_ref().filter(same).filter(|_| !all(word));
        if let Some(at) = shared.and_then(|w| known.iter().position(|k| *k == Some(w))) {
            of.push(at);
            continue;
        }
        // As much of it as they all begin with.
        let mut words: Vec<&str> = name.split_whitespace().collect();
        if shared.is_some() {
            for (other, _) in asked
                .iter()
                .zip(&firsts)
                .skip(i + 1)
                .filter(|o| o.1 == word)
            {
                let same = (words.iter().zip(other.split_whitespace()))
                    .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count();
                words.truncate(same.max(1));
            }
        }
        let mut letters = words.join(" ");
        if let Some(c) = letters.chars().next() {
            letters.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
        }
        of.push(names.len());
        names.push(letters.into());
        known.push(shared);
    }
    (names, of)
}

/// Which of them a page belongs to that no search led to, by its address and
/// its name. One that names none stands where it finds room.
pub(in crate::shell) fn belongs(names: &[SharedString], url: &str, title: &str) -> Option<usize> {
    let plain = |s: &str| {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect::<String>()
    };
    let (url, title) = (plain(url), plain(title));
    let named = |s: &str| {
        let word = s.split_whitespace().next().map(plain).unwrap_or_default();
        word.chars().count() > 2 && (url.contains(&word) || title.contains(&word))
    };
    names.iter().position(|n| named(n))
}

/// How the pages stand side by side in this width: how many columns there
/// are, and what stands in each, from the top.
fn lanes(
    hits: &[Hit],
    threads: &[SharedString],
    order: &[String],
    width: f32,
) -> (usize, Vec<Vec<Lane>>) {
    let most = match width {
        w if w >= 1000. => 4,
        w if w >= BOTH => 3,
        w if w >= 460. => 2,
        _ => 1,
    };
    let mut seen = HashSet::new();
    let mut shown: Vec<usize> = (0..hits.len())
        .filter(|i| hits[*i].fate != Fate::Failed && seen.insert(hits[*i].id()))
        .collect();
    shown.sort_by_key(|i| {
        let id = hits[*i].id();
        let came = order.iter().position(|o| *o == id);
        (hits[*i].card.is_none(), came.unwrap_or(usize::MAX))
    });
    if threads.len() <= 1 {
        // One thing is looked for: the page that is open leads, and the
        // others stand beside it.
        let columns = most.min(3);
        let beside = columns - 1;
        let lane = |pages: Vec<usize>, room: usize| Lane {
            name: SharedString::default(),
            more: pages.len().saturating_sub(room),
            pages: pages.into_iter().take(room).collect(),
        };
        if beside == 0 {
            return (1, vec![vec![lane(shown, MORE + 1)]]);
        }
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); columns];
        for (n, i) in shown.into_iter().enumerate() {
            out[if n == 0 { 0 } else { 1 + (n - 1) % beside }].push(i);
        }
        out.retain(|pages| !pages.is_empty());
        let lanes = out.into_iter().map(|pages| vec![lane(pages, MORE)]);
        return (columns, lanes.collect());
    }
    // Where no page opened its name leads nowhere. It comes back with the
    // first one that does.
    let of = |t: usize| hits.iter().filter(move |h| h.thread == t);
    let leads = |t: &usize| of(*t).next().is_none() || of(*t).any(|h| h.fate != Fate::Failed);
    let mut threads: Vec<_> = (0..threads.len()).zip(threads).collect();
    if threads
        .iter()
        .any(|(t, _)| of(*t).any(|h| h.fate != Fate::Failed))
    {
        threads.retain(|(t, _)| leads(t));
    }
    let columns = threads.len().min(most);
    let mut out: Vec<Vec<Lane>> = (0..columns).map(|_| Vec::new()).collect();
    for (at, (t, name)) in threads.iter().enumerate() {
        let t = *t;
        let pages: Vec<usize> = shown
            .iter()
            .copied()
            .filter(|i| hits[*i].thread == t)
            .collect();
        // With more to look for than there are columns, each says less.
        let room = 1 + if threads.len() > columns { 1 } else { MORE };
        out[at % columns].push(Lane {
            name: (*name).clone(),
            more: pages.len().saturating_sub(room),
            pages: pages.into_iter().take(room).collect(),
        });
    }
    (columns, out)
}

/// The first `part` of a way through these points.
fn grown(points: &[Point], part: f32) -> Vec<Point> {
    let long = |a: Point, b: Point| (a.x - b.x).abs() + (a.y - b.y).abs();
    let all: f32 = points.windows(2).map(|w| long(w[0], w[1])).sum();
    let mut left = all * part.clamp(0., 1.);
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for two in points.windows(2) {
        let step = long(two[0], two[1]);
        if step <= 0. {
            continue;
        }
        if left < step {
            out.push(two[0] + (two[1] - two[0]).scaled(left / step));
            break;
        }
        left -= step;
        out.push(two[1]);
    }
    out
}

impl AnswerLayer {
    pub(in super::super) fn asked_large(
        &mut self,
        q: &QuestionCard,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        self.settled = look.reduce_motion;
        let asked = zephium_host::cards::runs::regional(&super::super::after::first_line(&q.words));
        let step = if width >= BOTH && asked.chars().count() <= LONG {
            text::display()
        } else {
            text::heading()
        };
        let asked = look::words(asked, step, 4, look.ink.primary, s);
        let asked = self.coming("asked", asked, sight);
        let early = q.early.as_ref().filter(|_| !q.done && q.leans.is_none());
        let early = early.map(|early| self.early(early, q, sight, cx));
        let leans = q.leans.clone().filter(|_| !q.done);
        let early = early.or_else(|| {
            // It is said, and not yet a headline.
            let said = look::words(leans.clone()?, text::lead(), 3, look.ink.primary, s);
            Some(self.opening(("leans", &leans?), said))
        });
        let asks = q.asks.clone().filter(|_| !q.done);
        let asks = asks.map(|asks| self.asks_first(asks, sight, cx));
        let state = self.state(q, sight).map(IntoElement::into_any_element);
        let ended = state.is_some();
        let now = state.or_else(|| {
            let mark = creature::small(creature::State::Reads, s.of(size::control_s()));
            let step = self.step_now()?;
            let line = text::lead();
            let step = look::words(step, line, 1, look.ink.secondary, s);
            let high = f32::from(line.line.max(size::control_s()));
            // It makes room together with the pages under it.
            Some(self.glide(key("now"), width, high, doing(mark, step, s), sight))
        });
        let rooted = now.is_some() && !ended;
        let reads = self.reads_of(q, width, rooted, sight, cx);
        let over = if rooted { space::s4() } else { space::s16() };
        div()
            .w(s.at(width))
            .flex()
            .flex_col()
            .child(asked)
            .children(early.map(|early| div().pt(s.of(space::s12())).child(early)))
            .children(asks.map(|asks| div().pt(s.of(space::s12())).child(asks)))
            .children(now.map(|now| div().pt(s.of(space::s12())).child(now)))
            .children(reads.map(|reads| div().pt(s.of(over)).child(reads)))
            .into_any_element()
    }

    /// What a page says outright, with the page it stands on, while others
    /// are read to be sure of it.
    fn early(
        &mut self,
        early: &Early,
        q: &QuestionCard,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Div {
        let (s, look) = (sight.scale, sight.look);
        let site = crate::media::site(&early.url).unwrap_or_default();
        let icon = q.hits.iter().find(|h| h.url == early.url);
        let icon = icon.and_then(|hit| hit.icon.clone());
        let go = self.lead_to(early.url.clone(), cx);
        let from = div()
            .id("early-from")
            .role(gpui::Role::Link)
            .aria_label(format!("Open {}", early.title))
            .flex()
            .items_center()
            .gap(s.of(space::s6()))
            .cursor_pointer()
            .child(look::site_mark(icon, &site, 16., &look, s))
            .child(look::words(site, text::small(), 1, look.ink.tertiary, s))
            .tab_index(0)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                go(window, cx);
            });
        let said = look::words(early.words.clone(), text::heading(), 2, look.ink.primary, s);
        let both = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(s.of(space::s6()))
            .child(said)
            .child(from);
        self.opening(("early", &early.words), both)
    }

    /// What only they know, asked while the work goes on, and the line they
    /// say it in.
    fn asks_first(&mut self, asks: SharedString, sight: &Sight, cx: &mut Context<Self>) -> Div {
        let (s, look) = (sight.scale, sight.look);
        let step = text::reading();
        let mark = creature::small(creature::State::Asks, s.of(size::control_s()));
        let says = look::words(asks.clone(), text::lead(), 3, look.ink.primary, s);
        let line = match &self.reply {
            Some((state, _)) => gpui::Styled::h(Input::new(state), s.of(step.line))
                .appearance(false)
                .px_0()
                .py_0()
                .text_size(s.step(step).size)
                .aria_label(asks.clone())
                .into_any_element(),
            None => look::words("Your answer", step, 1, look.ink.tertiary, s).into_any_element(),
        };
        let field = div()
            .id("reply")
            .w(s.at(REPLY))
            .max_w_full()
            .px(s.of(space::s12()))
            .py(s.of(space::s6()))
            .rounded(s.of(radius::row()))
            .bg(look.fill.quiet)
            .text_color(look.ink.primary)
            .cursor_text()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.focus_reply(window, cx);
            }))
            .child(line);
        let both = div()
            .flex()
            .items_start()
            .gap(s.at(IN - TRUNK * 2.))
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s8()))
                    .child(says)
                    .child(field),
            );
        self.opening(("asks", &asks), both)
    }

    fn focus_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (state, _) = self.reply.get_or_insert_with(|| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder("Your answer"));
            let sub = cx.subscribe_in(&state, window, |_, state, e, window, cx| {
                if !matches!(e, InputEvent::PressEnter { .. }) {
                    return cx.notify();
                }
                let words = state.read(cx).value().trim().to_owned();
                if !words.is_empty() && words.len() <= zephium_host::cards::runs::MOST_WORDS {
                    state.update(cx, |state, cx| state.set_value("", window, cx));
                    cx.emit(AnswerIntent::Said(words));
                }
            });
            (state, sub)
        });
        state.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The same while the answer is being said over it.
    pub(super) fn still_reads(&mut self, on: On, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (s, look) = (on.sight.scale, on.sight.look);
        let now = on.doc.next.clone().map(|step| {
            let mark = creature::small(creature::State::Reads, s.of(size::control_s()));
            let step = look::words(step, text::lead(), 1, look.ink.secondary, s);
            doing(mark, step, s)
        });
        let q = self.question.take();
        let reads = (q.as_ref()).and_then(|q| self.reads_of(q, on.width, true, on.sight, cx));
        self.question = q;
        let both = div()
            .flex()
            .flex_col()
            .children(now)
            .children(reads.map(|reads| div().pt(s.of(space::s4())).child(reads)));
        Some(both.into_any_element())
    }

    /// The search as it branches out, in a place of its own that moves as one.
    fn reads_of(
        &mut self,
        q: &QuestionCard,
        width: f32,
        rooted: bool,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.reads.open.clear();
        let (el, high) = self.branches(q, width, rooted, None, sight, cx)?;
        (self.reads.on, self.reads.left) = (true, None);
        Some(self.glide(key("reads"), width, high, el, sight))
    }

    /// What of it does not go to the foot fades where it stood.
    pub(super) fn reads_gone(
        &mut self,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if std::mem::take(&mut self.reads.on) && !sight.look.reduce_motion {
            self.reads.left = Some(Instant::now());
        }
        self.reads.open.clear();
        let part = eased(self.reads.left?);
        if part >= 1. {
            self.reads.left = None;
            return None;
        }
        let at = self.spots.borrow().of(key("reads"))?;
        let from = self.paper()?.origin;
        let q = self.question.take()?;
        let gone = self.branches(&q, width, false, Some(1. - part), sight, cx);
        self.question = Some(q);
        let (el, high) = gone?;
        let s = sight.scale;
        Some(
            el.absolute()
                .left(s.at(at.origin.x - from.x))
                .top(s.at(at.origin.y - from.y))
                .w(s.at(width))
                .h(s.at(high)),
        )
    }

    /// Everything that branches out, and how high it is. `goes` is how much of
    /// it is still seen once it is over.
    fn branches(
        &mut self,
        q: &QuestionCard,
        width: f32,
        rooted: bool,
        goes: Option<f32>,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<(Div, f32)> {
        let (columns, lanes) = lanes(&q.hits, &q.threads, &self.reads.order, width);
        if lanes.iter().flatten().all(|l| l.pages.is_empty()) && q.threads.len() <= 1 {
            return None;
        }
        let s = sight.scale;
        let trace = self.trace(cx);
        let still = sight.look.reduce_motion;
        let column = ((width - APART * (columns - 1) as f32) / columns as f32).floor();
        let wide = column - IN;
        let mut lines: Vec<Vec<Point>> = Vec::new();
        let mut dots: Vec<(Point, f32)> = Vec::new();
        let mut kids: Vec<AnyElement> = Vec::new();
        let mut tall = 0f32;
        for (n, lane) in lanes.iter().enumerate() {
            let x = n as f32 * (column + APART);
            let trunk = x + TRUNK;
            let mut y = 0.;
            let mut from = Vec::new();
            if rooted {
                from.extend([Point::new(TRUNK, 0.), Point::new(TRUNK, PARTS)]);
                from.push(Point::new(trunk, PARTS));
                y = PARTS;
            }
            for group in lane {
                if group.name.is_empty() {
                    y += if rooted { NEAR } else { 0. };
                } else {
                    let mid = y + NAMED - NEAR + 9.;
                    let at = Point::new(trunk, mid);
                    let part = self.came(("branch", &group.name));
                    from.push(at);
                    lines.push(grown(&from, part));
                    dots.push((at, part));
                    from = vec![at];
                    let name = say(
                        group.name.clone(),
                        text::label(),
                        1,
                        sight.look.ink.primary,
                        s,
                    );
                    let name = place(Rect::new(x + IN, mid - 9., wide, 18.), s).child(name);
                    kids.push(name.opacity(part * goes.unwrap_or(1.)).into_any_element());
                    y = mid + 9. + NEAR;
                }
                for (nth, i) in group.pages.iter().enumerate() {
                    let hit = &q.hits[*i];
                    let first = nth == 0;
                    let url = key(("page", hit.url.as_str()));
                    let own = key(("reads", hit.id()));
                    let picture = self.seen_of(hit, first, cx);
                    let high = PageSeen::height(wide, !picture.is_none());
                    let to = Rect::new(x + IN, y, wide, high);
                    let at = match goes {
                        Some(_) => to,
                        None => self.reads.slot(own, to, still),
                    };
                    let (part, seen) = (self.came(("reads", hit.id())), goes.unwrap_or(1.));
                    let mid = at.origin.y + f32::from(card::head()) / 2.;
                    from.push(Point::new(trunk, mid));
                    from.push(Point::new(at.origin.x, mid));
                    lines.push(grown(&from, part));
                    from = vec![Point::new(trunk, mid)];
                    y += high;
                    if goes.is_none() || !self.reads.went.contains(&url) {
                        let live = first && goes.is_none() && self.lies_open(hit, url);
                        let page = PageSeen {
                            title: hit.title.clone(),
                            whose: Whose {
                                name: hit.site.clone(),
                                icon: self.tuned(&hit.icon, &sight.look),
                            },
                            picture,
                            live,
                            reads: hit.fate == Fate::Reading,
                            over: self.at == Some(url as usize),
                            focused: false,
                            turning: self.turning,
                            scale: s,
                        };
                        let go = hit.open.clone().map_or(Go::Nowhere, Go::Found);
                        let name = format!("{}, {}", hit.title, hit.site);
                        let page = self
                            .opens(url as usize, name, go, sight, &trace, cx)
                            .child(page);
                        let page = div().opacity(part * seen).child(page);
                        let page = match goes {
                            None => self.rides(url, at.size.x, at.size.y, page, sight),
                            Some(_) => page.size_full().into_any_element(),
                        };
                        kids.push(place(at, s).child(page).into_any_element());
                    }
                    let (words, most) = match hit.fate {
                        Fate::Read => (&hit.found, if first { FIRST_LINES } else { LINES }),
                        _ => (&hit.says, LINES),
                    };
                    if !words.is_empty() {
                        let under = Rect::new(
                            at.origin.x + UNDER,
                            at.origin.y + at.size.y + UNDER,
                            wide - UNDER,
                            Taken::height(words, wide - UNDER, most, cx),
                        );
                        y += UNDER + under.size.y;
                        let taken = Taken {
                            words: words.clone(),
                            lines: most,
                            wide: wide - UNDER,
                            drawn: match hit.fate {
                                Fate::Read => self.pen_at(&hit.found).max(0.001),
                                _ => 0.,
                            },
                            scale: s,
                        };
                        let taken = place(under, s).opacity(part * seen).child(taken);
                        kids.push(taken.into_any_element());
                    }
                    y += NEXT;
                }
                if group.more > 0 {
                    let more = match group.more {
                        1 => "1 more page".to_string(),
                        n => format!("{n} more pages"),
                    };
                    let more = say(more, text::small(), 1, sight.look.ink.tertiary, s);
                    let at = Rect::new(x + IN + UNDER, y - UNDER, wide, 16.);
                    let more = place(at, s).opacity(goes.unwrap_or(1.)).child(more);
                    kids.push(more.into_any_element());
                    y += NEXT;
                }
            }
            tall = tall.max(y - NEXT);
        }
        let ink = sight.ink(false);
        let lines: Vec<Cable> = lines
            .into_iter()
            .map(|line| Cable {
                points: line
                    .iter()
                    .map(|p| gpui::point(s.at(p.x), s.at(p.y)))
                    .collect(),
                ink,
                dot: false,
            })
            .collect();
        let dots = dots.into_iter().map(|(at, part)| {
            let r = f32::from(line::dot()) * 1.5 * part;
            place(Rect::new(at.x - r, at.y - r, r * 2., r * 2.), s)
                .rounded_full()
                .bg(ink)
        });
        let under = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .opacity(goes.unwrap_or(1.))
            .child(cables(lines, s))
            .children(dots);
        let el = div().relative().child(under).children(kids);
        Some((el, tall.max(0.)))
    }

    /// What a page is seen by while it is read. Only the first of a line has
    /// the room for it.
    fn seen_of(&mut self, hit: &Hit, first: bool, cx: &mut Context<Self>) -> Still {
        if !first {
            return Still::None;
        }
        let own = || hit.picture.clone().map(super::super::parts::still);
        if hit.card.is_some() && !self.shows_nothing(hit) {
            return own().unwrap_or(Still::Coming);
        }
        match self.look_of(&hit.url, cx) {
            Still::None => own().unwrap_or(Still::None),
            look => look,
        }
    }

    /// Whether a page was read some time ago and there is still nothing to be
    /// seen of it. No empty plate waits for that.
    fn shows_nothing(&self, hit: &Hit) -> bool {
        let lies = |card: &CardId| self.reads.seated.contains(card);
        let read = self.landed.get(&hit.url).map(Instant::elapsed);
        hit.fate == Fate::Read
            && !hit.card.as_ref().is_some_and(lies)
            && read.is_some_and(|since| since > motion::open() * 12)
    }

    /// Whether the canvas draws the page there itself. One that is open and
    /// not there yet is asked to come.
    fn lies_open(&mut self, hit: &Hit, key: u64) -> bool {
        let Some(card) = hit.card.filter(|_| self.doc.is_none()) else {
            return false;
        };
        self.reads.open.push((card, key));
        // One that has loaded may still be all white. What was read is there.
        self.reads.turned |= match hit.fate {
            Fate::Read => self.reads.unread.remove(&card),
            _ => self.reads.unread.insert(card),
        };
        self.reads.seated.contains(&card)
    }

    /// How far the pen has come along what was taken from a page.
    fn pen_at(&self, taken: &str) -> f32 {
        self.landed.get(taken).map_or(1., |at| {
            let part = at.elapsed().as_secs_f32() / motion::pen().as_secs_f32().max(0.001);
            let part = part.clamp(0., 1.);
            // It sets out at once and comes to rest.
            1. - (1. - part).powi(2)
        })
    }

    /// Another question begins, and what was open for this one goes back.
    pub(in super::super) fn forget_reads(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.reads).seats.is_empty() {
            cx.emit(Seats);
        }
    }

    /// Says where the open pages belong, once that has changed.
    pub(in super::super) fn settle_seats(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.doc.is_some() {
            self.reads.open.clear();
            self.reads.turned |= !std::mem::take(&mut self.reads.unread).is_empty();
        }
        let noted = self.noted.iter().filter(|_| self.is_written_out());
        let noted: Vec<_> = noted
            .map(|(card, _)| (*card, super::note::note_key()))
            .collect();
        let most = self.reads.open.len() + noted.len();
        let seats: Vec<(CardId, Rect)> = {
            let spots = self.spots.borrow();
            let open = self.reads.open.iter();
            let rect = |r: Rect| {
                let whole = |p: Point| Point::new(p.x.round(), p.y.round());
                Rect {
                    origin: whole(r.origin),
                    size: whole(r.size),
                }
            };
            open.map(|(card, key)| (*card, *key))
                .chain(noted)
                .filter_map(|(card, key)| Some((card, rect(spots.of(key)?))))
                .collect()
        };
        if seats.len() < most {
            // Its place is known once it was laid out.
            window.request_animation_frame();
        }
        if seats != self.reads.seats || std::mem::take(&mut self.reads.turned) {
            self.reads.seats = seats;
            cx.emit(Seats);
        }
    }

    /// Whether what stands there is a text that is a note of theirs.
    fn is_written_out(&self) -> bool {
        let stands = self.doc.as_ref().and_then(|(doc, _)| doc.stands.as_ref());
        stands.is_some_and(|layout| matches!(layout.stands, Stands::Note { .. }))
    }

    /// The open pages among what lies there.
    pub(in crate::shell) fn seated_pages(&self) -> impl Iterator<Item = CardId> + '_ {
        let read =
            |(card, _): &&(CardId, Rect)| self.reads.open.iter().any(|(open, _)| open == card);
        self.reads.seats.iter().filter(read).map(|(card, _)| *card)
    }

    /// Whether there is something to see on it already.
    pub(in crate::shell) fn unread(&self) -> &HashSet<CardId> {
        &self.reads.unread
    }

    /// Where open pages lie while they are read.
    pub(in crate::shell) fn seats(&self) -> &[(CardId, Rect)] {
        &self.reads.seats
    }

    /// The canvas has them there now.
    pub(in crate::shell) fn have_seats(&mut self, cx: &mut Context<Self>) {
        let seated = self.reads.seats.iter().map(|(card, _)| *card).collect();
        if self.reads.seated != seated {
            self.reads.seated = seated;
            cx.notify();
        }
    }

    /// The ground that open pages and words share while they are read.
    pub(in crate::shell) fn clearing(&self) -> Option<Rect> {
        (self.doc.is_none() && !self.reads.seated.is_empty())
            .then(|| self.paper())
            .flatten()
    }

    /// What the run does right now, in words.
    pub(in super::super) fn step_now(&self) -> Option<SharedString> {
        Some(match self.now.as_ref().map(|n| &n.1)? {
            Now::Working(step) => step.clone(),
            Now::Starting => "Getting started".into(),
            Now::Stopping => "Stopping".into(),
            Now::NeedsPage(_) => "Waiting for a page to open".into(),
            _ => return None,
        })
    }
}

/// Who is at work and what it does, over the lines that go down from it.
fn doing(who: impl IntoElement, step: impl IntoElement, s: Scale) -> Div {
    div()
        .flex()
        .items_center()
        .gap(s.at(IN - TRUNK * 2.))
        .child(who)
        .child(step)
}

fn place(at: Rect, s: Scale) -> Div {
    div()
        .absolute()
        .left(s.at(at.origin.x))
        .top(s.at(at.origin.y))
        .w(s.at(at.size.x))
        .h(s.at(at.size.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(url: &str, thread: usize, fate: Fate) -> Hit {
        Hit {
            url: url.into(),
            thread,
            fate,
            ..Hit::default()
        }
    }

    #[test]
    fn pages_stand_under_what_they_were_looked_for() {
        let hits = [
            hit("a", 0, Fate::Read),
            hit("b", 1, Fate::Reading),
            hit("c", 0, Fate::Failed),
            hit("d", 0, Fate::Reading),
        ];
        let order = ["d", "a", "b"].map(String::from);
        let names = ["Price".into(), "Privacy".into()];
        let (columns, all) = lanes(&hits, &names, &order, 1108.);
        assert_eq!(columns, 2);
        assert_eq!(all[0][0].pages, vec![3, 0]);
        assert_eq!(all[1][0].pages, vec![1]);
        let (columns, all) = lanes(&hits, &names, &order, 400.);
        assert_eq!((columns, all[0].len()), (1, 2));
        // Nothing of the other opened, so its name isn't left alone.
        let hits = [hit("a", 0, Fate::Read), hit("b", 1, Fate::Failed)];
        let (columns, all) = lanes(&hits, &names, &order, 1108.);
        assert_eq!((columns, all[0][0].name.as_ref()), (1, "Price"));
        let (columns, _) = lanes(&hits[1..], &names, &order, 1108.);
        assert_eq!(columns, 2);
    }

    #[test]
    fn searches_for_one_thing_stand_together_and_pages_find_theirs() {
        let asked = [
            "Plausible Analytics pricing",
            "Umami analytics pricing",
            "Plausible cookies consent",
            "best folding bike",
            "best small bike",
            "Umami self hosting",
        ];
        let (names, of) = subjects(&asked.map(SharedString::from), |_| true);
        let first = "Best folding bike";
        assert_eq!(names, ["Plausible", "Umami", first, "Best small bike"]);
        assert_eq!(of, [0, 1, 0, 2, 3, 1]);
        let page = belongs(&names, "https://umami.is/pricing", "Pricing");
        assert_eq!(page, Some(1));
        assert_eq!(belongs(&names, "https://a.example/", "Bikes"), None);
        // All about one thing: what sets them apart is the rest.
        let (names, _) = subjects(&["GPUI layout".into(), "GPUI text".into()], |_| true);
        assert_eq!(names, ["GPUI layout", "GPUI text"]);
        // "What" is no name, however often a heading begins with it.
        let asked = ["What it is", "What it costs", "How it feels"].map(SharedString::from);
        let (names, _) = subjects(&asked, |w| w == "GPUI");
        assert_eq!(names, asked);
    }

    #[test]
    fn the_page_it_is_at_leads_its_line() {
        let card = |n: usize, thread| Hit {
            card: Some(CardId::generate()),
            ..hit(["a", "b", "c"][n], thread, Fate::Reading)
        };
        let hits = vec![card(0, 0), card(1, 1), card(2, 0)];
        let mut q = QuestionCard {
            shows: hits[2].card,
            threads: vec!["One".into(), "Two".into()],
            hits,
            leans: None,
            early: None,
            asks: None,
            pages: vec![],
            at: Point::new(0., 0.),
            words: "".into(),
            plan: vec![],
            kept: "".into(),
            done: false,
        };
        let mut reads = Reads::default();
        reads.note(&q);
        let (_, all) = lanes(&q.hits, &q.threads, &reads.order, 1108.);
        assert_eq!(all[0][0].pages, vec![2, 0]);
        assert_eq!(all[1][0].pages, vec![1]);
        // It goes on to the other line, and this one keeps its order.
        q.shows = q.hits[1].card;
        reads.note(&q);
        let (_, all) = lanes(&q.hits, &q.threads, &reads.order, 1108.);
        assert_eq!(all[0][0].pages, vec![2, 0]);
    }

    #[test]
    fn one_line_of_search_leads_with_the_page_that_is_open() {
        let mut hits: Vec<Hit> = ["a", "b", "c", "d"]
            .map(|url| hit(url, 0, Fate::Read))
            .into();
        hits[2].card = Some(CardId::generate());
        let order: Vec<String> = hits.iter().map(Hit::id).collect();
        let (columns, all) = lanes(&hits, &[], &order, 1108.);
        let pages: Vec<_> = all.iter().map(|l| l[0].pages.clone()).collect();
        assert_eq!((columns, pages), (3, vec![vec![2], vec![0, 3], vec![1]]));
    }

    #[test]
    fn a_line_grows_along_its_way() {
        let way = [
            Point::new(0., 0.),
            Point::new(0., 10.),
            Point::new(30., 10.),
        ];
        assert_eq!(grown(&way, 1.), way.to_vec());
        assert_eq!(grown(&way, 0.5), vec![way[0], way[1], Point::new(10., 10.)]);
        assert_eq!(grown(&way, 0.), vec![way[0], way[0]]);
    }
}
