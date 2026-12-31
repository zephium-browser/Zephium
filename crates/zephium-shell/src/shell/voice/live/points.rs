//! What they point at while they talk: pieces of the page in front, or cards.
//! A piece has a number while they speak, and only that number and what kind
//! of thing it is leave this computer with their voice. Its words go along
//! only where they then ask something about it.
use super::*;
use gpui::Task;
use zephium_host::cards::runs::Picked;
use zephium_host::contract::{PagePointed, PagePointedKind};
use zephium_host::looks::{self, LookAsk};

/// So long somebody may point within one breath.
const LOOKS: usize = 60;
const MOST: usize = 4;
/// So many are compared, and have a ring at the same time.
const RINGS: usize = 2;
const MOST_NAME: usize = 36;
const WORDS: usize = 600;
const HIDDEN: &str = "{ display: none !important; }";

pub(super) struct Thing {
    pub kind: PagePointedKind,
    name: String,
    is: Picked,
}

/// A thing of a page that was taken out of sight by a word.
struct Hidden {
    site: String,
    id: String,
}

#[derive(Default)]
pub(super) struct Points {
    page: Option<CardId>,
    pub things: Vec<Thing>,
    /// What the hand was on when it was last looked at.
    last: Option<Under>,
    ringed: bool,
    hidden: Vec<Hidden>,
    hidden_ever: usize,
    looks: Option<Task<()>>,
}

#[derive(Clone, PartialEq)]
enum Under {
    Piece(String),
    Card(CardId),
}

/// What is taken along with words about pieces of a page.
#[derive(Default)]
pub(in crate::shell) struct Meant {
    pub picked: Option<Picked>,
    /// The words of more than one.
    pub quote: Option<String>,
}

impl Meant {
    fn new(pieces: &[&Thing]) -> Self {
        match pieces {
            [] => Self::default(),
            [one] => Self {
                picked: Some(one.is.clone()),
                quote: None,
            },
            more => {
                let each = more.iter().enumerate();
                let each = each.map(|(n, one)| format!("{}. {}", n + 1, one.is.words));
                Self {
                    picked: None,
                    quote: Some(each.collect::<Vec<_>>().join("\n\n")),
                }
            }
        }
    }
}

/// The numbers words begin with, and the words.
pub(super) fn named(text: &str) -> (Vec<&str>, &str) {
    let mut rest = text.trim();
    let mut refs = vec![];
    loop {
        let (first, more) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let number = first.strip_prefix(['#', '@']);
        if number.is_none_or(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit())) {
            return (refs, rest);
        }
        refs.push(first);
        rest = more.trim_start();
    }
}

impl Points {
    fn get(&self, page: Option<CardId>, reference: &str) -> Option<&Thing> {
        let n = reference.strip_prefix('#')?.parse::<usize>().ok()?;
        let here = page.is_some() && self.page == page;
        self.things.get(n.checked_sub(1)?).filter(|_| here)
    }

    /// Puts what the hand is on after the others, once it rests there.
    fn rests(&mut self, on: Under) -> bool {
        let again = self.last.as_ref() == Some(&on);
        self.last = Some(on);
        again
    }
}

impl Shell {
    /// Follows their hand for as long as they speak. What it is on when they
    /// begin counts at once.
    pub(super) fn follow_hand(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.let_go_points(cx);
        let page = self.front_card();
        let task = cx.spawn_in(w, async move |weak, cx| {
            for n in 0..LOOKS {
                let asked = weak.update_in(cx, |s, w, cx| match page {
                    Some(page) if s.front_card() == Some(page) => {
                        s.pages.borrow().under(&s.store.link, page)
                    }
                    Some(_) => None,
                    None => {
                        s.hand_on_canvas(w, cx);
                        None
                    }
                });
                match asked {
                    Err(_) => return,
                    Ok(Some(asked)) => {
                        let found = asked.await.ok().flatten();
                        let _ = weak.update(cx, |s, cx| s.hand_on_page(page, found, n == 0, cx));
                    }
                    Ok(None) if page.is_some() => return,
                    Ok(None) => {}
                }
                cx.background_executor()
                    .timer(zephium_ui::tokens::motion::points())
                    .await;
            }
        });
        if let Some(active) = &mut self.voice.live {
            active.points.page = page;
            active.points.looks = Some(task);
        }
    }

    /// What they pointed at stays known until they speak again.
    pub(super) fn leave_hand(&mut self) {
        if let Some(active) = &mut self.voice.live {
            active.points.looks = None;
        }
    }

    pub(in crate::shell) fn let_go_points(&mut self, cx: &mut Context<Self>) {
        let Some(active) = &mut self.voice.live else {
            return;
        };
        let points = &mut active.points;
        points.looks = None;
        points.things.clear();
        points.last = None;
        if let (true, Some(page)) = (std::mem::take(&mut points.ringed), points.page) {
            self.pages.borrow().unring(&self.store.link, page);
        }
        self.point_at(None, cx);
    }

    pub(super) fn hand_on_page(
        &mut self,
        page: Option<CardId>,
        found: Option<PagePointed>,
        first: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.voice.live.as_mut() else {
            return;
        };
        let points = &mut active.points;
        if points.page != page || points.looks.is_none() {
            return;
        }
        let found = found.filter(|f| !f.protected);
        let Some((selector, found)) = found.and_then(|mut f| Some((f.selector.take()?, f))) else {
            points.last = None;
            return;
        };
        if !(points.rests(Under::Piece(selector.clone())) || first)
            || points.things.len() == MOST
            || points.things.iter().any(|t| t.is.selector == selector)
        {
            return;
        }
        points.things.push(Thing {
            kind: found.kind,
            name: found.label.chars().take(MOST_NAME).collect(),
            is: Picked {
                selector,
                words: found.text.chars().take(WORDS).collect(),
            },
        });
        // A hand that only lies there is no pointing yet.
        if !first {
            let last = points.things.len() - 1;
            self.ring_things(&[last]);
        }
        self.describe_again(cx);
    }

    fn hand_on_canvas(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.place != Place::Canvas {
            return;
        }
        let at = self.drop_world(w.mouse_position(), cx);
        let card = view::under(self, at);
        let Some(active) = self.voice.live.as_mut() else {
            return;
        };
        let Some(card) = card else {
            active.points.last = None;
            return;
        };
        if !active.points.rests(Under::Card(card)) {
            return;
        }
        let new = active.turn.as_mut().is_some_and(|t| t.view.points(card));
        if new {
            self.point_at(Some(card), cx);
            self.describe_again(cx);
        }
    }

    /// The service hears what they mean before they are done speaking.
    fn describe_again(&self, _: &mut Context<Self>) {
        if let Some(active) = &self.voice.live
            && let Some(turn) = &active.turn
        {
            let view = turn.view.describe(self, &turn.selected);
            active.session.describe(view);
        }
    }

    /// Shows on the page which things are meant.
    fn ring_things(&mut self, which: &[usize]) {
        let still = self.reduce();
        let Some(active) = self.voice.live.as_mut() else {
            return;
        };
        let points = &mut active.points;
        let Some(page) = points.page else { return };
        let pages = self.pages.borrow();
        for (at, n) in which.iter().enumerate().take(RINGS) {
            let Some(thing) = points.things.get(*n) else {
                continue;
            };
            let ring = match which {
                [_] => (*n % RINGS + 1) as u8,
                _ => (at + 1) as u8,
            };
            let selector = thing.is.selector.clone();
            pages.ring(&self.store.link, page, selector, ring, still);
            points.ringed = true;
        }
    }

    /// The pieces that were named by their numbers, or none where one of them
    /// isn't there.
    pub(super) fn meant(&mut self, page: Option<CardId>, refs: &[&str]) -> Option<Meant> {
        if refs.is_empty() {
            return Some(Meant::default());
        }
        if refs.len() > RINGS {
            return None;
        }
        let points = &self.voice.live.as_ref()?.points;
        let things: Option<Vec<_>> = refs.iter().map(|r| points.get(page, r)).collect();
        let meant = Meant::new(&things?);
        let which: Vec<_> = refs.iter().filter_map(|r| r[1..].parse().ok()).collect();
        let which: Vec<usize> = which.into_iter().map(|n: usize| n - 1).collect();
        self.ring_things(&which);
        Some(meant)
    }

    /// Takes what they point at out of their sight, brings it back, or leaves
    /// it so for good. Nobody else sees any of it.
    pub(super) fn hide_spoken(
        &mut self,
        text: &str,
        page: Option<CardId>,
        cx: &mut Context<Self>,
    ) -> Status {
        let url = page.and_then(|page| self.store.address(page));
        let Some((url, site)) = url.and_then(|url| Some((url.to_string(), looks::site(url)?)))
        else {
            return Status::Unavailable;
        };
        let Some(active) = &mut self.voice.live else {
            return Status::Unavailable;
        };
        let points = &mut active.points;
        let word = text.trim().trim_end_matches('.').to_lowercase();
        if word == "keep" {
            let of: Vec<_> = points.hidden.extract_if(.., |h| h.site == site).collect();
            if of.is_empty() {
                return Status::Unavailable;
            }
            for Hidden { site, id } in of {
                self.browse(m::Ask::Look(LookAsk::Keep { site, id }), cx);
            }
            return Status::Submitted;
        }
        if word == "back" {
            let Some(at) = points.hidden.iter().rposition(|h| h.site == site) else {
                return Status::Unavailable;
            };
            let Hidden { site, id } = points.hidden.remove(at);
            self.browse(m::Ask::Look(LookAsk::Remove { site, id }), cx);
            return Status::Submitted;
        }
        let (refs, _) = named(text);
        let [one] = refs.as_slice() else {
            return Status::Unavailable;
        };
        let Some(thing) = points.get(page, one) else {
            return Status::Unavailable;
        };
        let name = match thing.name.trim() {
            "" => "Without one thing".to_owned(),
            name => format!("Without {name}"),
        };
        let css = format!("{} {HIDDEN}", thing.is.selector);
        points.hidden_ever += 1;
        let id = format!("said-{}-{}", self.question_serial, points.hidden_ever);
        points.hidden.push(Hidden {
            site,
            id: id.clone(),
        });
        self.let_go_points(cx);
        let ask = LookAsk::Put { url, id, name, css };
        self.browse(m::Ask::Look(ask), cx);
        Status::Submitted
    }

    /// What is read out to them is marked where it stands on the page in front.
    pub(in crate::shell) fn mark_said(&self, view: &answer::AnswerView) {
        let Some(page) = self.front_card().filter(|_| self.voice.live.is_some()) else {
            return;
        };
        let Some(doc) = &self.connected.agent.document else {
            return;
        };
        let mut quotes: Vec<String> = vec![];
        for n in view.blocks.iter().flat_map(answer::Block::citations) {
            let source = doc.sources.get(usize::from(n).wrapping_sub(1));
            let Some(source) = source.filter(|s| s.card == page) else {
                continue;
            };
            if quotes.len() < 3 && !quotes.contains(&source.text) {
                quotes.push(source.text.clone());
            }
        }
        if !quotes.is_empty() {
            self.pages.borrow().mark(&self.store.link, page, quotes);
        }
    }
}

/// What a thing is, without a word of it.
pub(super) fn kind(kind: PagePointedKind) -> &'static str {
    match kind {
        PagePointedKind::Link => "link",
        PagePointedKind::Button => "button",
        PagePointedKind::Field => "field",
        PagePointedKind::Picture => "picture",
        PagePointedKind::Text => "text",
    }
}
