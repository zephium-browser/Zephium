//! Answers with a shape of their own, one for each: what they look like
//! without asking anything.

use std::sync::Arc;

use gpui::SharedString;
use zephium_shell::answer::{AnswerView, Block, Cell, Listing, Part, Source, Twofold};
use zephium_ui::parts::answer::{DayEvent, Reading};
use zephium_ui::sign::Sign;

use super::{page_picture, site_icon, Site};

pub const NAMES: [&str; 9] = [
    "time", "convert", "words", "flight", "stays", "rooms", "day", "letter", "compare",
];

fn s(words: &str) -> SharedString {
    words.to_owned().into()
}

fn text(title: &str, words: &str, sources: Vec<u16>) -> Part {
    Part::Text {
        title: s(title),
        text: s(words),
        sources,
        live: false,
    }
}

fn end(clock: Option<(u8, u8)>, large: &str, name: &str, note: &str) -> Reading {
    Reading {
        clock,
        large: s(large),
        name: s(name),
        note: s(note),
    }
}

fn pair(from: Reading, to: Reading, about: &str, sign: Option<Sign>) -> Twofold {
    Twofold {
        name: s(""),
        price: s(""),
        from,
        to,
        about: s(about),
        sign,
        alike: false,
        source: None,
    }
}

fn listing(name: &str, about: &str, price: &str, source: u16) -> Part {
    Part::Listing(Listing {
        name: s(name),
        about: s(about),
        price: s(price),
        source,
    })
}

pub fn view(kind: u8) -> AnswerView {
    let (asked, parts) = match NAMES[kind as usize] {
        "time" => (
            "When it is 16:00 in Los Angeles, what time is it in Warsaw?",
            vec![Part::Pair(pair(
                end(Some((16, 0)), "16:00", "Los Angeles", "Saturday, 19 December"),
                end(Some((1, 0)), "01:00", "Warsaw", "Sunday, 20 December"),
                "Warsaw is 9 hours ahead, so it is already the next day.",
                None,
            ))],
        ),
        "convert" => (
            "12 miles in km",
            vec![Part::Pair(pair(
                end(None, "12", "miles", ""),
                end(None, "19.31", "kilometers", ""),
                "",
                Some(Sign::Forward),
            ))],
        ),
        "words" => (
            "Who wrote The Master and Margarita?",
            vec![text(
                "",
                "Mikhail Bulgakov. He worked on it from 1928 until he died in 1940.",
                vec![1],
            )],
        ),
        "flight" => {
            let flight = |name: &str, price: &str, from: &str, to: &str, source| {
                Part::Pair(Twofold {
                    name: s(name),
                    price: s(price),
                    alike: true,
                    source: Some(source),
                    ..pair(
                        end(None, from, "Berlin BER", ""),
                        end(None, to, "Lisbon LIS", ""),
                        "",
                        Some(Sign::Trip),
                    )
                })
            };
            (
                "Flights from Berlin to Lisbon on 13 March",
                vec![
                    text(
                        "Fly with TAP in the morning",
                        "It costs €22 more than the evening flight and gives you the whole afternoon there.",
                        vec![1],
                    ),
                    flight("TAP Air Portugal", "€118", "07:05", "10:00", 1),
                    flight("easyJet", "€96", "20:40", "23:35", 2),
                ],
            )
        }
        "stays" => (
            "A quiet place to stay in Alfama for two, under €160 a night",
            vec![
                text(
                    "Take the Memmo Alfama",
                    "It is the only one of the three on a street without cars, and it has a terrace over the river.",
                    vec![1, 2],
                ),
                listing("Memmo Alfama", "Travessa das Merceeiras · 9.2", "€154 a night", 1),
                listing("Santiago de Alfama", "Rua de Santiago · 9.4", "€159 a night", 2),
                listing("Solar dos Mouros", "Rua do Milagre de Santo António", "€121 a night", 3),
            ],
        ),
        "rooms" => (
            "Which rooms does the Memmo Alfama have in March?",
            vec![
                text("Three kinds of room", "All of them are free on 13 and 14 March.", vec![1]),
                listing("Alfama room", "18 m², a view of the street", "€154", 1),
                listing("River room", "20 m², a view of the Tagus", "€182", 1),
                listing("Terrace room", "24 m², its own terrace", "€231", 1),
            ],
        ),
        "day" => {
            let event = |from, to, title: &str, source| DayEvent {
                from,
                to,
                title: s(title),
                source,
            };
            (
                "Plan Saturday in Lisbon for us",
                vec![Part::Day {
                    date: s("Saturday, 14 March"),
                    events: vec![
                        event(540, 600, "Breakfast at Pastelaria Santo António", Some(1)),
                        event(615, 735, "The castle, before the groups come", Some(2)),
                        event(780, 870, "Lunch at O Velho Eurico", Some(1)),
                        event(990, 1080, "Tram 28 to Estrela and the garden", None),
                        event(1200, 1320, "Fado at Tasca do Chico", Some(2)),
                    ],
                }],
            )
        }
        "letter" => (
            "Write to the hotel and ask for a late check-in",
            vec![Part::Letter {
                to: s("reservations@hotel.example"),
                subject: s("Late arrival on Friday 13 March"),
                body: s("Hello,\n\nWe booked a river room from 13 to 15 March. Our flight lands at 23:35, so we will be with you a little after midnight.\n\nCould you tell us how to get in at that time?\n\nThank you"),
                source: None,
            }],
        ),
        _ => {
            let row = |name: &str, a: &str, b: &str| {
                vec![
                    Cell::Label(s(name)),
                    Cell::Observed(s(a), 1),
                    Cell::Observed(s(b), 2),
                ]
            };
            (
                "Sony WH-1000XM5 or Bose QuietComfort for long flights?",
                vec![
                    text(
                        "Take the Bose",
                        "It is lighter and sits softer over ten hours, and it blocks engine noise as well. The Sony only wins on battery, which both have more than enough of.",
                        vec![1, 2],
                    ),
                    Part::Table {
                        title: s("Side by side"),
                        columns: vec![s(""), s("Sony WH-1000XM5"), s("Bose QuietComfort")],
                        rows: vec![
                            row("Price", "$328", "$299"),
                            row("Weight", "250 g", "235 g"),
                            row("Battery", "30 hours with ANC on", "24 hours with ANC on"),
                            row("Folds", "Only flat", "Into a small case"),
                        ],
                        sources: vec![1, 2],
                        pick: Some(2),
                    },
                    Part::Chart {
                        title: s("Battery"),
                        unit: s("hours"),
                        points: vec![
                            (s("Sony WH-1000XM5"), 1, 30.),
                            (s("Bose QuietComfort"), 2, 24.5),
                        ],
                    },
                ],
            )
        }
    };
    let sites = [
        (Site::Product, "Memmo", "Memmo Alfama: the hotel"),
        (Site::Shop, "Booking", "Santiago de Alfama, Lisbon"),
        (Site::News, "Lonely Planet", "Where to stay in Alfama"),
    ];
    let cited = matches!(NAMES[kind as usize], "time" | "convert" | "letter");
    let sources = sites
        .into_iter()
        .filter(|_| !cited)
        .enumerate()
        .map(|(i, (site, name, title))| Source {
            card: None,
            site: s(name),
            icon: Some(Arc::new(zephium_shell::media::render(site_icon(site)))),
            title: s(title),
            entered: false,
            url: Some(format!("https://site-{i}.example/").into()),
            live: false,
            picture: Some(Arc::new(zephium_shell::media::render(page_picture(
                site, false,
            )))),
        })
        .collect();
    AnswerView {
        said: None,
        stands: None,
        made: None,
        road: None,
        card: 0.into(),
        asked: s(asked),
        blocks: (1..)
            .zip(parts)
            .map(|(id, part)| Block { id, part })
            .collect(),
        sources,
        next: None,
    }
}
