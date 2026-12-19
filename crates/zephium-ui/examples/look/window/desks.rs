//! What the window shows: workspaces, the cards on them and how the sidebar
//! tells about them.

use gpui::{point, px, size as area, Pixels, Point, SharedString, Size};

use super::cards::page_card_height;
use super::pages::Page;
use super::pictures::{CARD, LARGE};
use zephium_ui::movement::Opening;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::space;

/// The width of the canvas the cards were laid out on.
pub const LAID_OUT: Pixels = px(1180.);

#[derive(Clone, Debug)]
pub enum Kind {
    Page {
        page: Page,
        width: Pixels,
    },
    Answer,
    Agent,
    Note {
        title: SharedString,
        lines: Vec<SharedString>,
    },
    File,
    Reviews,
}

#[derive(Clone, Debug)]
pub struct Card {
    pub id: usize,
    pub kind: Kind,
    /// From the middle of the canvas's top, so cards stay together when the
    /// window grows.
    pub at: Point<Pixels>,
    pub size: Size<Pixels>,
    /// The folder it is listed under.
    pub folder: Option<&'static str>,
    /// The higher of two cards is drawn over the other.
    pub height: usize,
    pub lift: Opening,
    /// Set once it is taken away.
    pub leaving: Option<Opening>,
}

impl Card {
    pub fn name(&self) -> SharedString {
        match &self.kind {
            Kind::Page { page, .. } => page.title().into(),
            Kind::Answer => "Which pair to take".into(),
            Kind::Agent => "Checking prices".into(),
            Kind::Note { title, .. } => title.clone(),
            Kind::File => "Flight to Tokyo".into(),
            Kind::Reviews => "Reviews".into(),
        }
    }
    pub fn sign(&self) -> Option<Sign> {
        match self.kind {
            Kind::Page { .. } | Kind::Agent => None,
            Kind::Answer => Some(Sign::Answer),
            Kind::Note { .. } => Some(Sign::Note),
            Kind::File => Some(Sign::Pdf),
            Kind::Reviews => Some(Sign::Folder),
        }
    }
    pub fn page(&self) -> Option<Page> {
        match self.kind {
            Kind::Page { page, .. } => Some(page),
            _ => None,
        }
    }
}

/// A line between two cards, and how far down each it ends.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub from: (usize, f32),
    pub to: (usize, f32),
}

pub struct Desk {
    pub name: SharedString,
    pub sign: Sign,
    /// Words at the end of its row.
    pub end: Option<SharedString>,
    /// What it says while there is nothing on it.
    pub empty: &'static str,
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
    /// How far the canvas has been moved.
    pub pan: Point<Pixels>,
}

impl Desk {
    pub fn new(name: impl Into<SharedString>, sign: Sign) -> Self {
        Self {
            name: name.into(),
            sign,
            end: None,
            empty: "Nothing here yet",
            cards: Vec::new(),
            links: Vec::new(),
            pan: Point::default(),
        }
    }
    fn end(mut self, end: &'static str) -> Self {
        self.end = Some(end.into());
        self
    }
    fn empty(mut self, empty: &'static str) -> Self {
        self.empty = empty;
        self
    }
    /// Lays a card over all the others, where it stays.
    pub fn raise(&mut self, id: usize) {
        let top = self.cards.iter().map(|card| card.height).max();
        if let Some(card) = self.cards.iter_mut().find(|card| card.id == id) {
            card.height = top.unwrap_or_default() + 1;
        }
    }
    /// Everything a person would count on it.
    pub fn count(&self) -> usize {
        let here = self.cards.iter().filter(|card| card.leaving.is_none());
        here.map(|card| match card.kind {
            Kind::Reviews => REVIEWS.len(),
            _ => 1,
        })
        .sum()
    }
}

pub const REVIEWS: [Page; 3] = [Page::Review, Page::Thread, Page::Video];

/// Hands out cards with their own numbers.
struct Maker(usize);

impl Maker {
    /// `at` counts from the left of the canvas the cards were laid out on.
    fn card(&mut self, kind: Kind, at: Point<Pixels>, size: Size<Pixels>) -> Card {
        self.0 += 1;
        Card {
            id: self.0,
            kind,
            at: at - point(LAID_OUT / 2., px(0.)),
            size,
            folder: None,
            height: 0,
            lift: Opening::lift(),
            leaving: None,
        }
    }

    fn page(&mut self, page: Page, width: Pixels, at: Point<Pixels>) -> Card {
        let size = area(width, page_card_height(width));
        self.card(Kind::Page { page, width }, at, size)
    }

    fn note(
        &mut self,
        title: &'static str,
        lines: &[&'static str],
        at: Point<Pixels>,
        size: Size<Pixels>,
    ) -> Card {
        let kind = Kind::Note {
            title: title.into(),
            lines: lines.iter().map(|line| (*line).into()).collect(),
        };
        self.card(kind, at, size)
    }

    fn today(&mut self) -> Desk {
        let guide = point(LAID_OUT / 2. - LARGE * 0.75, px(242.));
        let mut desk = Desk::new("Today", Sign::Today).end("Fri 18");
        desk.cards = vec![
            self.page(Page::Guide, LARGE, guide),
            self.note(
                "Saturday",
                &[
                    "Return the old pair before noon.",
                    "Call Maya about the flat, then nothing.",
                ],
                point(guide.x + LARGE + space::s32(), guide.y),
                area(px(240.), px(102.)),
            ),
        ];
        desk
    }

    fn headphones(&mut self) -> Desk {
        let gap = space::s24();
        let top = px(68.);
        let right = LAID_OUT - gap - CARD;
        let agent = self.card(Kind::Agent, point(right, top), area(CARD, px(318.)));
        let answer_at = point(
            LAID_OUT / 2. - px(310.),
            super::field::open_height() + space::s32(),
        );
        let answer = self.card(Kind::Answer, answer_at, area(px(620.), px(398.)));
        let shops: Vec<Card> = [Page::Sony, Page::Bose, Page::Sennheiser]
            .into_iter()
            .enumerate()
            .map(|(i, page)| {
                let y = top + (page_card_height(CARD) + gap) * i as f32;
                let mut card = self.page(page, CARD, point(gap, y));
                card.folder = Some("Shops");
                card
            })
            .collect();
        let reviews = self.card(
            Kind::Reviews,
            point(answer_at.x, answer_at.y + answer.size.height + gap),
            answer.size,
        );
        let note_y = top + agent.size.height + gap;
        let note = self.note(
            "What matters",
            &[
                "Twelve hours to Tokyo on 7 January, then ten days there.",
                "Has to sit over my glasses and fold into a small bag.",
            ],
            point(right, note_y),
            area(CARD, px(134.)),
        );
        let file = self.card(
            Kind::File,
            point(right, note_y + note.size.height + gap),
            area(CARD, px(57.)),
        );
        let mut desk = Desk::new("Headphones", Sign::Headphones);
        desk.links = shops
            .iter()
            .map(|shop| Link {
                from: (shop.id, 0.5),
                to: (answer.id, 0.3),
            })
            .chain([Link {
                from: (note.id, 0.5),
                to: (answer.id, 0.3),
            }])
            .collect();
        desk.cards = [agent, answer]
            .into_iter()
            .chain(shops)
            .chain([reviews, note, file])
            .collect();
        desk
    }

    fn tokyo(&mut self) -> Desk {
        let mut desk = Desk::new("Tokyo in January", Sign::Trip);
        let at = point(LAID_OUT / 2. - LARGE * 0.75, px(200.));
        desk.cards = vec![
            self.page(Page::Guide, LARGE, at),
            self.card(
                Kind::File,
                point(at.x + LARGE + space::s32(), at.y),
                area(CARD, px(57.)),
            ),
            self.note(
                "To book",
                &["Seats 14A and 14B.", "A table for two on the first night."],
                point(at.x + LARGE + space::s32(), at.y + px(57.) + space::s24()),
                area(CARD, px(102.)),
            ),
        ];
        desk
    }
}

/// The places of the window: the workspaces, then the ones that are always
/// there.
pub struct Desks {
    pub all: Vec<Desk>,
    /// How many of them stand at the foot of the sidebar.
    pub fixed: usize,
    next: Maker,
}

impl Desks {
    pub const TODAY: usize = 0;
    pub const HEADPHONES: usize = 1;
    pub const TOKYO: usize = 2;

    pub fn new() -> Self {
        let mut next = Maker(0);
        let all = vec![
            next.today(),
            next.headphones(),
            next.tokyo(),
            Desk::new("Zephium 2.0", Sign::Canvas),
            Desk::new("GPUI video", Sign::Film),
            Desk::new("Needs you", Sign::NeedsYou).empty("Nothing needs you"),
            Desk::new("Tasks", Sign::Task)
                .end("3")
                .empty("All done for today"),
            Desk::new("System", Sign::Settings).empty("Everything runs well"),
        ];
        Self {
            all,
            fixed: 3,
            next,
        }
    }

    pub fn workspaces(&self) -> usize {
        self.all.len() - self.fixed
    }

    /// Adds an empty workspace and says where.
    pub fn add(&mut self) -> usize {
        let at = self.workspaces();
        self.all
            .insert(at, Desk::new("New workspace", Sign::Canvas));
        at
    }

    /// A note to write in, for the middle of an empty canvas.
    pub fn note(&mut self, desk: usize) -> usize {
        let size = area(px(240.), px(80.));
        let at = point((LAID_OUT - size.width) / 2., px(300.));
        let card = self
            .next
            .note("New note", &["Write what you need."], at, size);
        let id = card.id;
        self.all[desk].cards.push(card);
        id
    }
}
