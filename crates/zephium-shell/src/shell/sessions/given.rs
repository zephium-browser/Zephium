//! What a piece of work begins from: what is said of it, what it is called by
//! it, and that it lies beside it.

use zephium_host::cards::outside::{named, Selected};
use zephium_ui::sign::Sign;

use super::layer::{HIGH, WIDE};
use super::model::{Unread, Work};
use super::*;

/// The room between what was given and the work that began with it.
const APART: f32 = 96.;
/// So much is said where nothing was typed with what was given.
pub(super) const CARE: &str = "Take care of this.";

fn is_page(given: &Given) -> bool {
    matches!(
        given,
        Given::Card {
            sign: Sign::Page,
            ..
        }
    )
}

/// The pages among these, and what each is called.
pub(super) fn pages(given: &[Given]) -> HashMap<CardId, SharedString> {
    let pages = given.iter().filter(|g| is_page(g));
    pages
        .filter_map(|g| match g {
            Given::Card { card, title, .. } => Some((*card, title.clone())),
            _ => None,
        })
        .collect()
}

/// What a page is called without the names of its site after it.
pub(super) fn short(title: &str) -> &str {
    let title = title.split(" · ").next().unwrap_or(title);
    title.split(" | ").next().unwrap_or(title).trim()
}

const THIS: &[&str] = &["this", "that", "it", "these", "those", "them"];

/// The words that say something, where a few of them only point at what they
/// have before them.
fn pointing(words: &str) -> Option<Vec<String>> {
    const LITTLE: &[&str] = &[
        "please", "can", "could", "you", "just", "now", "and", "the", "for", "me",
    ];
    let said: Vec<String> = words
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty() && !LITTLE.contains(&w.as_str()))
        .collect();
    let points = said.iter().any(|w| THIS.contains(&w.as_str()));
    (points && said.len() <= 4).then_some(said)
}

/// Whether these words say nothing that the name of the work does not.
pub(super) fn only_points(words: &str) -> bool {
    pointing(words).is_some()
}

/// A name for the work. Words that only point at what was given say nothing
/// alone, so it is called by that: by `about` first, then by a page.
pub(super) fn title(
    words: &str,
    given: &[Given],
    about: impl Fn(CardId) -> bool,
) -> (String, bool) {
    let rank = |g: &&Given| match g {
        Given::Card { card, .. } if about(*card) => 0,
        given if is_page(given) => 1,
        _ => 2,
    };
    let mut all: Vec<_> = given.iter().collect();
    all.sort_by_key(rank);
    let first = all.into_iter().find_map(|g| match g {
        Given::Card { title, .. } if !title.trim().is_empty() => Some(short(title)),
        _ => None,
    });
    let (Some(first), Some(said)) = (first, pointing(words)) else {
        return (named(words), false);
    };
    let does = said.first().filter(|w| !THIS.contains(&w.as_str()));
    let title = match does.map(String::as_str) {
        Some("fix" | "solve" | "repair") => format!("Fix: {first}"),
        _ => first.to_owned(),
    };
    (title, true)
}

/// What was said beyond the sentence the work is called by.
pub(super) fn beyond<'a>(words: &'a str, title: &str) -> &'a str {
    let (words, title) = (words.trim(), title.trim());
    let same = |(a, b): (char, char)| a.to_lowercase().eq(b.to_lowercase());
    let known = words.chars().zip(title.chars()).take_while(|p| same(*p));
    if title.is_empty() || known.count() < title.chars().count() {
        return words;
    }
    let rest = words.char_indices().nth(title.chars().count());
    let rest = rest.map_or("", |(at, _)| &words[at..]);
    if rest.starts_with(char::is_alphanumeric) {
        return words;
    }
    rest.trim_start_matches(|c: char| c.is_whitespace() || ".,:;!?".contains(c))
}

/// A page about something that is wrong or wanted.
pub(super) fn an_issue(url: &str) -> bool {
    ["/issues/", "/pull/", "/merge_requests/"]
        .iter()
        .any(|part| url.contains(part))
}

/// What holds both.
pub(super) fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    let (right, foot) = (a.end().x.max(b.end().x), a.end().y.max(b.end().y));
    Rect::new(x, y, right - x, foot - y)
}

impl Shell {
    /// Pages with what they say to anyone. The others go along with their name.
    pub(super) async fn read_along(
        outside: &zephium_host::cards::outside::Outside,
        scope: zephium_core::product::Scope,
        selected: &mut [Selected],
        pages: &HashMap<CardId, SharedString>,
    ) -> Vec<Unread> {
        let asked: Vec<_> = selected
            .iter()
            .filter(|s| s.words.is_none() && pages.contains_key(&s.card))
            .map(|s| s.card)
            .collect();
        if asked.is_empty() {
            return vec![];
        }
        let mut words = outside.page_words(scope, asked).await;
        let mut unread = vec![];
        for s in selected.iter_mut().filter(|s| s.words.is_none()) {
            let Some(title) = pages.get(&s.card) else {
                continue;
            };
            s.words = words.remove(&s.card);
            if s.words.is_none() {
                unread.push(Unread {
                    page: s.card,
                    title: short(title).to_owned().into(),
                    reads: false,
                });
            }
        }
        unread
    }

    /// The person lets it read this one page as it stands on their screen.
    pub(super) fn let_read(&mut self, card: CardId, page: CardId, cx: &mut Context<Self>) {
        let site = self.store.address(page);
        let site = site.and_then(zephium_host::product::site_of);
        let (Some(outside), Some(site), Some(known)) =
            (self.connected.outside.clone(), site, self.card(page))
        else {
            return self.notice("This page is not here any more.", cx);
        };
        let at = known.bounds.rect();
        let reads = move |on: bool| {
            move |w: &mut Work| {
                for one in w.unread.iter_mut().filter(|u| u.page == page) {
                    one.reads = on;
                }
            }
        };
        self.session_layer
            .update(cx, |l, cx| l.change(card, reads(true), cx));
        // Only what is on the screen can be read.
        self.touch(page);
        self.show_with(card, Some(at), cx);
        let scope = self.store.scope().0;
        cx.spawn(async move |this, cx| {
            let words = outside.shown_words(scope, page, &site).await;
            let _ = this.update(cx, |s, cx| {
                let Some(words) = words else {
                    s.session_layer
                        .update(cx, |l, cx| l.change(card, reads(false), cx));
                    s.notice("This page could not be read. Open it and try again.", cx);
                    return;
                };
                let given = s.given_card(page);
                let Some(title) = given.first().map(Given::title) else {
                    return;
                };
                s.session_layer.update(cx, |l, cx| {
                    l.change(card, |w| w.unread.retain(|u| u.page != page), cx)
                });
                s.working.read.insert(page, words);
                let words = format!("Here is what “{}” says.", short(&title));
                s.tell_session(card, words, given, false, cx);
            });
        })
        .detach();
    }

    /// Where these lie, if they lie here.
    fn around(&self, given: &[Given]) -> Option<Rect> {
        let mut all: Option<Rect> = None;
        for g in given {
            let Given::Card { card, .. } = g else {
                continue;
            };
            let Some(at) = self.card(*card).map(|c| c.bounds.rect()) else {
                continue;
            };
            all = Some(all.map_or(at, |all| around(all, at)));
        }
        all
    }

    /// A free place beside what it was given: at the right, below or at the
    /// left. None where all of that is taken, or it was given nothing.
    pub(super) fn place_by(&self, given: &[Given], card: CardId, cx: &gpui::App) -> Option<Point> {
        let around = self.around(given)?;
        let layer = self.session_layer.read(cx);
        let taken: Vec<Rect> = self
            .cards()
            .iter()
            .map(|c| c.bounds.rect())
            .chain(layer.places(card))
            .chain(self.day_rect())
            .collect();
        let free = |at: &Point| {
            let here = Rect::new(at.x - 32., at.y - 32., WIDE + 64., HIGH + 64.);
            !taken.iter().any(|t| t.overlaps(here))
        };
        let right = around.end().x + APART;
        let below = around.end().y + APART;
        let ways = [
            Point::new(right, around.origin.y),
            Point::new(around.origin.x, below),
            Point::new(around.origin.x - APART - WIDE, around.origin.y),
            Point::new(right, below),
            // Another one that began here lies there already.
            Point::new(right, around.origin.y + HIGH + APART),
            Point::new(right + WIDE + APART, around.origin.y),
        ];
        ways.into_iter().find(free)
    }

    /// What it was given and the work are seen as one from the beginning.
    pub(super) fn show_beside(&mut self, card: CardId, given: &[Given], cx: &mut Context<Self>) {
        self.view_with(card, self.around(given), true, cx);
    }

    /// The view goes only as far as it takes to see the work, and with what it
    /// is about where both have room.
    pub(super) fn show_with(&mut self, card: CardId, with: Option<Rect>, cx: &mut Context<Self>) {
        self.view_with(card, with, false, cx);
    }

    pub(super) fn view_with(
        &mut self,
        card: CardId,
        with: Option<Rect>,
        far: bool,
        cx: &mut Context<Self>,
    ) {
        /// Smaller than this it is only told of, and so in a few words.
        const READ: f32 = 0.68;
        /// From this far off those words have a size of their own.
        const TOLD: f32 = 0.58;
        /// Smaller than this nothing else is known again.
        const KNOWN: f32 = 0.4;
        let Some(at) = self.session_layer.read(cx).bounds(card) else {
            return;
        };
        let both = with.map_or(at, |with| around(at, with));
        let area = self.area();
        let free = area.free;
        let camera = self.canvas.read(cx).camera();
        let seen = |r: Rect| {
            let r = camera.project(r, area.view);
            r.origin.x >= free.origin.x
                && r.origin.y >= free.origin.y
                && r.end().x <= free.end().x
                && r.end().y <= free.end().y
        };
        if camera.zoom() >= READ && seen(both) {
            return;
        }
        let fits = |r: &Rect| (free.size.x / (r.size.x + 64.)).min(free.size.y / (r.size.y + 48.));
        let most = match fits(&both) {
            fits if fits >= READ => 1.,
            fits if far && fits >= KNOWN => TOLD,
            _ => 0.,
        };
        if most == 0. {
            if camera.zoom() < READ || !seen(at) {
                self.show_session(card, cx);
            }
            return;
        }
        let zoom = fits(&both).min(most);
        let off = free.center() - area.view.center();
        let center = Point::new(
            both.center().x - off.x / zoom,
            both.center().y - off.y / zoom,
        );
        self.canvas
            .update(cx, |c, cx| c.glide(Camera::new(center, zoom), cx));
    }

    /// What lies here and was given to a piece of work: a line leads from
    /// each to it.
    pub(in crate::shell) fn given_lines(&self) -> Vec<(CardId, CardId)> {
        let tasks = &self.store.state.attention.tasks;
        let from = |card: &CardId, run| {
            let live = self.working.live.get(card);
            let now = live.into_iter().flat_map(|l| &l.given);
            let now = now.filter_map(|g| match g {
                Given::Card { card, .. } => Some(*card),
                _ => None,
            });
            let before = tasks.get(&run).into_iter();
            let before = before.flat_map(|(task, _)| task.context.cards.iter().copied());
            let card = *card;
            before
                .chain(now)
                .map(move |g| (g, card))
                .collect::<Vec<_>>()
        };
        self.run_cards()
            .iter()
            .filter_map(|(id, card)| match card.kind {
                zephium_core::product::CardKind::AgentSession(run) => Some(from(id, run)),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_name_says_is_not_said_again() {
        let words = "Make an opening. The sun sinks.";
        assert_eq!(beyond(words, "Make an opening"), "The sun sinks.");
        assert_eq!(beyond("make an opening", "Make an opening"), "");
        assert_eq!(beyond(words, "Make an open"), words);
        assert_eq!(beyond(words, "Make an…"), words);
        assert_eq!(beyond("Slower", "Make an opening"), "Slower");
    }

    fn card(n: u128, title: &str, page: bool) -> Given {
        Given::Card {
            card: CardId::from(n),
            title: title.to_owned().into(),
            sign: if page { Sign::Page } else { Sign::Note },
        }
    }

    #[test]
    fn it_is_called_by_what_it_was_given_where_the_words_only_point_at_it() {
        let issue = "\"Don't!\" becomes don-t · Issue #80 · sindresorhus/slugify · GitHub";
        let given = [card(1, issue, true), card(2, "How to see it", false)];
        let name = |words| title(words, &given, |_| false).0;
        assert_eq!(name("Fix this."), "Fix: \"Don't!\" becomes don-t");
        assert_eq!(name(CARE), "\"Don't!\" becomes don-t");
        assert_eq!(
            name("Look at this and say what is wrong with the tests"),
            named("Look at this and say what is wrong with the tests")
        );
        assert_eq!(title("Fix this", &[], |_| false).0, named("Fix this"));
        let source = [card(3, "index.js at main", true), given[0].clone()];
        let name = title(CARE, &source, |c| c == CardId::from(1)).0;
        assert_eq!(name, "\"Don't!\" becomes don-t");
        assert!(an_issue("https://github.com/a/b/issues/80") && !an_issue("https://a.b/c"));
    }
}
