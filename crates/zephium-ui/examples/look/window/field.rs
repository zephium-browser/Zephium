//! What the field finds in the sample workspaces, and what is in it.

use gpui::{
    div, img, px, Anchor, Context, Div, IntoElement, ParentElement, Pixels, SharedString, Styled,
};

use super::desks::Desks;
use super::pages::Page;
use super::pictures::PRODUCT;
use super::{act, press, Workspace};
use zephium_ui::parts::field::{controls, height, Field, Found, Hang, Rest, Writing};
use zephium_ui::parts::{
    site, Body, Button, ButtonKind, KeyHint, Lead, ListRow, Menu, MenuButton, MenuItem, Opens,
    Segment, Segmented, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, space, text, ActiveLook as _};

/// What was typed for the pictures.
pub const ASKED: &str = "quiet headphones for long flights with glasses under $450";
/// The most rows under the field.
pub const ROWS: usize = 5;
/// Its height with every row there can be.
pub fn open_height() -> Pixels {
    height(ROWS)
}

/// Where a row leads.
#[derive(Clone, Copy, Debug)]
pub enum To {
    Search,
    Desk(usize),
    Card(usize, usize),
}

/// Something the field has found.
pub struct Hit {
    sign: Option<Sign>,
    page: Option<Page>,
    name: SharedString,
    detail: SharedString,
    end: Option<&'static str>,
    pub to: To,
}

/// What a thing is also found by, what is said about it and its price.
fn known(page: Option<Page>, desk: usize) -> (&'static str, &'static str, Option<&'static str>) {
    match (page, desk) {
        (Some(Page::Sony | Page::Bose), _) => ("headphones", "On this canvas", Some("$449")),
        (Some(Page::Sennheiser), _) => ("headphones", "Opened on Tuesday", Some("$379")),
        (Some(_), _) => ("plane", "Opened this morning", None),
        (None, Desks::TOKYO) => ("flights trip", "Workspace with your flight in it", None),
        _ => ("", "Workspace", None),
    }
}

/// What fits `typed`, best first.
pub fn found(typed: &str, agent: bool, desks: &Desks, here: usize) -> Vec<Hit> {
    let asked: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let fits = |name: &str, also: &str| {
        let of = format!("{name} {also}").to_lowercase();
        let mut words = of.split_whitespace();
        asked.is_empty()
            || words.any(|word| asked.iter().any(|a| a.len() > 1 && word.starts_with(a)))
    };
    let first = (!asked.is_empty()).then(|| Hit {
        sign: Some(if agent { Sign::Agent } else { Sign::Search }),
        page: None,
        name: if agent {
            "Ask the agent"
        } else {
            "Search the web"
        }
        .into(),
        detail: typed.to_string().into(),
        end: None,
        to: To::Search,
    });
    // What lies on the open canvas comes first.
    let all = || desks.all.iter().enumerate();
    let near = all().filter(move |(at, _)| *at == here);
    let far = all().filter(move |(at, _)| *at != here);
    let cards = near.chain(far).flat_map(|(at, desk)| {
        desk.cards.iter().filter_map(move |card| {
            let page = card.page()?;
            let (also, detail, end) = known(Some(page), at);
            Some((
                also,
                Hit {
                    sign: None,
                    page: Some(page),
                    name: card.name(),
                    detail: detail.into(),
                    end,
                    to: To::Card(at, card.id),
                },
            ))
        })
    });
    let places = desks.all[..desks.workspaces()]
        .iter()
        .enumerate()
        .map(|(at, desk)| {
            let (also, detail, _) = known(None, at);
            (
                also,
                Hit {
                    sign: Some(desk.sign),
                    page: None,
                    name: desk.name.clone(),
                    detail: detail.into(),
                    end: None,
                    to: To::Desk(at),
                },
            )
        });
    let mut seen = Vec::new();
    let mut things: Vec<Hit> = if asked.is_empty() {
        places.chain(cards).map(|(_, found)| found).collect()
    } else {
        cards
            .chain(places)
            .filter(|(also, found)| fits(&found.name, also))
            .map(|(_, found)| found)
            .collect()
    };
    things.retain(|found| {
        let new = !seen.contains(&found.name);
        seen.push(found.name.clone());
        new
    });
    first.into_iter().chain(things).take(ROWS).collect()
}

/// What the search looks for.
const MODES: [(&str, Sign); 4] = [
    ("Shopping", Sign::Shopping),
    ("Everything", Sign::Search),
    ("Pages", Sign::Pdf),
    ("Videos", Sign::Film),
];

impl Workspace {
    fn found_rows(&self, cx: &Context<Self>) -> Found {
        let look = cx.look();
        let slot = || {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(PRODUCT - space::s4())
        };
        let rows = self.found(cx).into_iter().enumerate().map(|(i, found)| {
            let lead = match (found.sign, found.page) {
                (Some(sign), _) => slot().child(Glyph::new(sign)),
                (None, Some(page)) => slot().child(match self.pictures.product(page) {
                    Some(product) => img(product)
                        .size(PRODUCT - space::s4())
                        .rounded(radius::mark()),
                    None => site(self.pictures.icon(page)),
                }),
                (None, None) => slot(),
            };
            let row = ListRow::new(("found", i), found.name)
                .lead(lead)
                .detail(found.detail)
                .on_press(press(act(&cx.entity(), move |this, window, cx| {
                    this.take_row(i, window, cx)
                })));
            match found.end {
                Some(end) => row.end(
                    div()
                        .step(text::body())
                        .figures()
                        .text_color(look.ink.secondary)
                        .child(end),
                ),
                None if i == self.row => row.end(KeyHint("↩".into())),
                None => row,
            }
        });
        let over = cx.entity();
        Found::new("found", rows.collect(), self.row, self.row_by_keys).on_over(
            move |row, _, cx| {
                over.update(cx, |this, cx| {
                    this.row = row;
                    this.row_by_keys = false;
                    cx.notify();
                })
            },
        )
    }

    fn controls(&self, typed: bool, cx: &Context<Self>) -> Div {
        let view = &cx.entity();
        let who = view.clone();
        let (name, sign) = MODES[self.mode];
        let modes = MODES.iter().enumerate().map(|(i, (name, sign))| {
            let item = MenuItem::new(("mode", i), *name)
                .sign(*sign)
                .on_press(press(act(view, move |this, _, _| this.mode = i)));
            if i == self.mode {
                item.ticked()
            } else {
                item
            }
        });
        let add = Menu::new("add-menu", px(200.)).group(vec![
            MenuItem::new("add-page", "A page").sign(Sign::Split),
            MenuItem::new("add-file", "A file").sign(Sign::Pdf),
            MenuItem::new("add-note", "A note")
                .sign(Sign::Note)
                .on_press(press(act(view, |this, window, cx| {
                    let id = this.desks.note(this.here);
                    this.turn_field(false, window, cx);
                    this.show(id, window, cx);
                }))),
        ]);
        let asks = Segmented::new(
            "ask-who",
            "Who answers",
            vec![
                Segment::new("Search").sign(Sign::Search),
                Segment::new("Agent").sign(Sign::Agent),
            ],
            usize::from(self.agent),
        )
        .on_change(move |who_answers, _, cx| {
            who.update(cx, |this, cx| {
                this.agent = who_answers == 1;
                cx.notify();
            })
        });
        let mode = Opens::new(
            "mode-opens",
            move |open, key| {
                MenuButton::new("mode", name)
                    .sign(sign)
                    .open(open)
                    .on_press(press(key))
            },
            Body::Menu(Menu::new("modes", px(200.)).group(modes.collect())),
        );
        let add = Opens::new(
            "add-opens",
            |open, key| {
                Button::icon("add", Sign::Add, "Add")
                    .on(open)
                    .on_press(press(key))
            },
            Body::Menu(add),
        )
        .anchor(Anchor::TopRight);
        let speak = Button::icon("voice", Sign::Speak, "Speak")
            .on(self.speaking)
            .on_press(press(act(view, |this, _, _| {
                this.speaking = !this.speaking
            })));
        let says = if self.agent { "Ask" } else { "Search" };
        let send = Button::icon("send", Sign::Send, says)
            .kind(ButtonKind::Main)
            .disabled(!typed)
            .on_press(press(act(view, |this, window, cx| {
                this.take_row(0, window, cx)
            })));
        controls(
            vec![asks.into_any_element(), mode.into_any_element()],
            vec![
                add.into_any_element(),
                speak.into_any_element(),
                send.into_any_element(),
            ],
        )
    }

    pub(super) fn field(&self, hang: Hang, cx: &Context<Self>) -> Field {
        const HINT: &str = "Search, ask or open";
        let typed = !self.input.read(cx).value().is_empty();
        let rest = Rest {
            lead: Lead::Sign(Sign::Search),
            words: HINT.into(),
            detail: None,
            aside: false,
            hint: true,
            keys: Some("⌘L".into()),
        };
        let writing = Writing {
            input: self.input.clone(),
            typed,
            hint: HINT.into(),
        };
        let mut field = Field::new(hang, rest, writing)
            .on_open(press(act(&cx.entity(), |this, window, cx| {
                this.turn_field(true, window, cx)
            })));
        if hang.open > 0. {
            field = field
                .part(self.controls(typed, cx))
                .part(self.found_rows(cx));
        }
        field
    }
}
