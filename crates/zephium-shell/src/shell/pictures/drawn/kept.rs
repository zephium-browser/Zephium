//! What was kept, seen, fetched and added, in the card.

use super::tasks::{field, sign, week};
use super::*;
use zephium_ui::parts::{Progress, Switch};

/// A page that was kept, and why.
#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub shot: &'static str,
    pub title: &'static str,
    pub site: &'static str,
    pub why: &'static str,
}

const fn page(
    shot: &'static str,
    title: &'static str,
    site: &'static str,
    why: &'static str,
) -> Kept {
    Kept {
        shot,
        title,
        site,
        why,
    }
}

pub(super) const LATER: [Kept; 2] = [
    page("nyt", "Easy miso ramen", "NYT Cooking", ""),
    page("hopper", "Nighthawks", "Wikipedia", ""),
];
pub(super) const LATELY: [Kept; 5] = [
    page(
        "teenage",
        "teenage engineering",
        "teenage.engineering",
        "How they show one thing at a time",
    ),
    page(
        "lisbon",
        "Lisbon, travel guide",
        "Wikivoyage",
        "Where to stay, by quarter",
    ),
    page(
        "stripe",
        "Stripe",
        "stripe.com",
        "The prices page, for ours",
    ),
    page(
        "sourdough",
        "Rustic sourdough bread",
        "King Arthur Baking",
        "",
    ),
    page("tokio", "Tokio tutorial", "tokio.rs", ""),
];
/// A shelf: its name, how much stands on it, and what lies on top.
pub(super) const SHELVES: [(&str, usize, [&str; 3]); 5] = [
    ("Lisbon in spring", 14, ["belem", "gulbenkian", "lisbon"]),
    ("New headphones", 7, ["rtings", "noise", "airpods"]),
    ("Rust", 23, ["rustbook", "tokio", "rustlings"]),
    ("Good interfaces", 31, ["linear", "teenage", "stripe"]),
    ("Cooking", 48, ["sourdough", "nyt", "carbonara"]),
];

/// The page in front, and the one press that keeps it.
fn here(look: &Look) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::control_l() + space::s4())
        .px(space::s8())
        .child(site("rustbook", look))
        .child(words("The Rust Programming Language", look.ink.secondary).flex_1())
        .child(
            Button::new("keep", "Keep")
                .kind(ButtonKind::Soft)
                .size(ButtonSize::Small),
        )
        .into_any_element()
}

/// Pictures of the pages on a shelf, one behind the other.
fn pile(top: &[&str; 3], look: &Look) -> Div {
    let (wide, high) = (size::menu_about(), size::control_m());
    let step = space::s4() + space::s2() / 2.;
    let mut pile = div()
        .relative()
        .flex_none()
        .w(wide + step * 2.)
        .h(high + step);
    for (i, name) in top.iter().enumerate().rev() {
        let back = i as f32;
        pile = pile.child(
            div()
                .absolute()
                .left(step * back)
                .bottom(step * back / 2.)
                .rounded(radius::mark())
                .bg(look.tone.raised)
                .shadow(look.shadow(Depth::Control))
                .child(thumb(name, wide, high, radius::mark(), look).opacity(1. - back * 0.35)),
        );
    }
    pile
}

fn shelf_row(i: usize, over: bool, look: &Look) -> AnyElement {
    let (name, count, top) = &SHELVES[i];
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::table_row() + space::s2())
        .px(space::s8())
        .rounded(radius::groove())
        .when(over, |el| el.bg(look.fill.quiet))
        .child(pile(top, look))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(*name, look.ink.primary))
                .child(
                    words(format!("{count} pages"), look.ink.tertiary)
                        .step(text::small())
                        .figures(),
                ),
        )
        .when(over, |el| {
            el.child(Button::new("open-all", "Open all").size(ButtonSize::Small))
        })
        .into_any_element()
}

/// A kept page: its picture, what it is, and why it was kept, where that was
/// said.
fn kept_row(p: &Kept, over: bool, look: &Look) -> AnyElement {
    let (wide, high) = (size::menu_about() + space::s8(), size::control_l());
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8() + space::s2())
        .py(space::s4())
        .px(space::s8())
        .rounded(radius::groove())
        .when(over, |el| el.bg(look.fill.quiet))
        .child(thumb(p.shot, wide, high, radius::mark(), look))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(p.title, look.ink.primary))
                .child(if p.why.is_empty() {
                    words(p.site, look.ink.tertiary).step(text::small())
                } else {
                    words(p.why, look.ink.secondary).step(text::small())
                }),
        )
        .into_any_element()
}

/// The first form: shelves with what lies on them, what to read, and what was
/// kept last with why.
pub(super) fn shelves(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let mut all = vec![find("Find what you kept", None, &look), here(&look)];
    all.push(group("Read later", 2, None, &look));
    all.extend(LATER.iter().map(|p| kept_row(p, false, &look)));
    all.push(group(
        "Shelves",
        0,
        Some(small("new-shelf", Sign::Add, "New shelf").into_any_element()),
        &look,
    ));
    all.extend((0..SHELVES.len()).map(|i| shelf_row(i, i == 1, &look)));
    all.push(group("Lately", 0, None, &look));
    all.extend(LATELY.iter().map(|p| kept_row(p, false, &look)));
    frame(s, named("Bookmarks", &look), all, &look)
}

/// The second form: everything is a picture, by what it is about.
pub(super) fn wall(s: &Shell, wide: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let gap = space::s8();
    let each = (wide - space::s8() * 4. - gap) / 2.;
    let tile = |shot: &'static str, name: &'static str| {
        div()
            .w(each)
            .flex()
            .flex_col()
            .gap(space::s4())
            .pb(space::s4())
            .child(thumb(shot, each, each * 0.66, radius::row(), &look))
            .child(words(name, look.ink.secondary).step(text::small()))
    };
    let part = |tiles: Vec<Div>| {
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(gap)
            .px(space::s8())
            .children(tiles)
            .into_any_element()
    };
    let all = vec![
        find("Find what you kept", None, &look),
        here(&look),
        group("Lisbon in spring", 14, None, &look),
        part(vec![
            tile("lisbon", "Lisbon, travel guide"),
            tile("belem", "Belém Tower"),
            tile("gulbenkian", "Gulbenkian Museum"),
            tile("tate", "Tate"),
        ]),
        group("New headphones", 7, None, &look),
        part(vec![
            tile("rtings", "Headphones, measured"),
            tile("airpods", "AirPods Max"),
            tile("noise", "Noise-cancelling headphones"),
            tile("bose", "Bose QuietComfort Ultra"),
        ]),
        group("Cooking", 48, None, &look),
        part(vec![
            tile("carbonara", "Carbonara"),
            tile("nyt", "Miso ramen"),
        ]),
    ];
    frame(s, named("Bookmarks", &look), all, &look)
}

/// One shelf, open in place.
pub(super) fn shelf(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let pages = [
        page(
            "lisbon",
            "Lisbon, travel guide",
            "Wikivoyage",
            "Where to stay, by quarter",
        ),
        page(
            "belem",
            "Belém Tower",
            "Wikipedia",
            "Closed on Mondays, go early",
        ),
        page(
            "gulbenkian",
            "Calouste Gulbenkian Museum",
            "gulbenkian.pt",
            "The garden is free",
        ),
        page("tate", "Portuguese paintings", "Tate", ""),
        page("carbonara", "What to cook there", "Serious Eats", ""),
    ];
    let head = back(
        "Bookmarks",
        vec![small("shelf-more", Sign::More, "More").into_any_element()],
        &look,
    );
    let mut all = vec![
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::s8())
            .p(space::s8())
            .child(div().step(text::title()).child("Lisbon in spring"))
            .child(
                words("14 pages, the last one kept on Sunday", look.ink.tertiary)
                    .step(text::small()),
            )
            .child(
                div()
                    .flex()
                    .gap(space::s6())
                    .pt(space::s4())
                    .child(
                        Button::new("as-workspace", "Open as a workspace").size(ButtonSize::Small),
                    )
                    .child(small("share-shelf", Sign::Share, "Share")),
            )
            .into_any_element(),
        div().h(space::s8()).into_any_element(),
    ];
    all.extend(
        pages
            .iter()
            .enumerate()
            .map(|(i, p)| kept_row(p, i == 1, &look)),
    );
    // A page that is gone still has its picture and its words.
    all.push(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .py(space::s4())
            .px(space::s8())
            .child(
                thumb(
                    "hopper",
                    size::menu_about() + space::s8(),
                    size::control_l(),
                    radius::mark(),
                    &look,
                )
                .opacity(0.5),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(words("Rooms above the river", look.ink.secondary))
                    .child(
                        words("Gone, its words are kept", look.ink.tertiary).step(text::small()),
                    ),
            )
            .into_any_element(),
    );
    frame(s, head, all, &look)
}

/// A line that hangs on the one above it, as the tabs of a group do.
fn hangs(last: bool, high: Pixels, look: &Look) -> AnyElement {
    let ink = look.stem;
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            zephium_ui::material::Branch {
                x: bounds.left() + size::icon_m() / 2.,
                top: bounds.top(),
                middle: bounds.center().y,
                to: bounds.right(),
                bend: space::s8(),
                width: px(1.),
                above: ink,
                branch: ink,
                below: (!last).then_some((ink, bounds.bottom())),
            }
            .paint(window)
        },
    )
    .flex_none()
    .w(size::icon_m())
    .h(high)
    .into_any_element()
}

fn seen_row(icon: AnyElement, name: &'static str, end: &'static str, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::row())
        .px(space::s8())
        .child(
            div()
                .flex()
                .flex_none()
                .w(size::icon_m())
                .justify_center()
                .child(icon),
        )
        .child(words(name, look.ink.primary).flex_1())
        .child(
            div()
                .flex_none()
                .step(text::small())
                .figures()
                .text_color(look.ink.tertiary)
                .child(end),
        )
}

fn under(
    last: bool,
    icon: AnyElement,
    name: &'static str,
    end: &'static str,
    look: &Look,
) -> AnyElement {
    let high = size::row() - space::s2();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s6())
        .h(high)
        .px(space::s8())
        .child(hangs(last, high, look))
        .child(
            div()
                .flex()
                .flex_none()
                .w(size::icon_s())
                .justify_center()
                .child(icon),
        )
        .child(words(name, look.ink.name).flex_1())
        .child(
            div()
                .flex_none()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(end),
        )
        .into_any_element()
}

/// The days that were, and what was done in them.
pub(super) fn history(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let search = || {
        Glyph::new(Sign::Search)
            .size(size::icon_s())
            .color(look.ink.secondary)
            .into_any_element()
    };
    let past = |days: Div| days;
    let mut all = vec![
        find("Find a page by its words", None, &look),
        past(week_back(&look)).pb(space::s4()).into_any_element(),
        group("Closed a moment ago", 0, None, &look),
        seen_row(site("mdn", &look), "CSS grid layout", "Reopen", &look).into_any_element(),
        group("Today", 0, None, &look),
        seen_row(search(), "quiet headphones for a plane", "14:20", &look).into_any_element(),
        under(
            false,
            site("rtings", &look),
            "Headphones, measured",
            "",
            &look,
        ),
        under(
            false,
            site("noise", &look),
            "Noise-cancelling headphones",
            "",
            &look,
        ),
        under(false, site("airpods", &look), "AirPods Max", "", &look),
        under(true, sign(Sign::More, false, &look), "5 more", "", &look),
        seen_row(site("linear", &look), "Linear", "13:05", &look).into_any_element(),
        seen_row(search(), "tickets belém tower", "11:48", &look).into_any_element(),
        under(false, site("belem", &look), "Belém Tower", "", &look),
        under(
            false,
            site("lisbon", &look),
            "Lisbon, travel guide",
            "",
            &look,
        ),
        under(
            true,
            dot(4).into_any_element(),
            "Kept in Lisbon in spring",
            "",
            &look,
        ),
        seen_row(
            site("rustbook", &look),
            "The Rust Programming Language",
            "09:31",
            &look,
        )
        .into_any_element(),
        seen_row(site("nasa", &look), "NASA", "09:12", &look).into_any_element(),
    ];
    all.push(group("Yesterday", 0, None, &look));
    all.extend([
        seen_row(search(), "miso ramen without a broth", "19:40", &look).into_any_element(),
        under(true, site("nyt", &look), "Easy miso ramen", "", &look),
        seen_row(site("fonts", &look), "Google Fonts", "16:22", &look).into_any_element(),
        seen_row(site("stripe", &look), "Stripe", "16:02", &look).into_any_element(),
        seen_row(site("moma", &look), "The collection", "15:10", &look).into_any_element(),
        seen_row(site("dezeen", &look), "Dezeen", "14:36", &look).into_any_element(),
    ]);
    frame(s, named("History", &look), all, &look)
}

/// The week that ends today.
fn week_back(look: &Look) -> Div {
    week(
        &[
            ("T", "24", 5),
            ("F", "25", 1),
            ("S", "26", 2),
            ("S", "27", 6),
            ("M", "28", 5),
            ("T", "29", 6),
            ("W", "30", 4),
        ],
        6,
        look,
    )
}

/// Found by words inside the pages.
pub(super) fn found(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let hit =
        |shot: &'static str, title: &'static str, said: [&'static str; 3], when: &'static str| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(space::s2())
                .px(space::s8())
                .py(space::s8())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .w(size::icon_m())
                                .justify_center()
                                .child(site(shot, &look)),
                        )
                        .child(words(title, look.ink.primary).flex_1())
                        .child(
                            div()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .child(when),
                        ),
                )
                .child(
                    div()
                        .pl(size::icon_m() + space::s8())
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(gpui::StyledText::new(said.concat()).with_highlights([(
                            said[0].len()..said[0].len() + said[1].len(),
                            gpui::HighlightStyle {
                                color: Some(look.ink.primary),
                                background_color: Some(look.marked),
                                ..Default::default()
                            },
                        )])),
                )
                .into_any_element()
        };
    let all = vec![
        find("", Some("monday"), &look),
        group("In what you read", 3, None, &look),
        hit(
            "belem",
            "Belém Tower",
            [
                "The tower is closed on ",
                "Monday",
                " and on the first of May.",
            ],
            "Today",
        ),
        hit(
            "gulbenkian",
            "Calouste Gulbenkian Museum",
            [
                "Open every day but ",
                "Monday",
                ", free after two on Sundays.",
            ],
            "Today",
        ),
        hit(
            "tate",
            "Tate Britain",
            ["Late opening on the first ", "Monday", " of the month."],
            "12 Dec",
        ),
        group("In names and addresses", 1, None, &look),
        seen_row(
            site("dezeen", &look),
            "Monday’s house of the week",
            "7 Dec",
            &look,
        )
        .into_any_element(),
    ];
    frame(s, named("History", &look), all, &look)
}

/// The face of a file: its own picture, or its kind.
fn face(shown: Result<&str, Sign>, look: &Look) -> AnyElement {
    let side = size::control_l();
    match shown {
        Ok(shot) => thumb(shot, side, side, radius::row(), look).into_any_element(),
        Err(kind) => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .bg(look.fill.quiet)
            .rounded(radius::row())
            .child(
                Glyph::new(kind)
                    .size(size::icon_m())
                    .color(look.ink.secondary),
            )
            .into_any_element(),
    }
}

fn file(
    shown: Result<&str, Sign>,
    name: &'static str,
    about: AnyElement,
    end: Vec<AnyElement>,
    over: bool,
    look: &Look,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8() + space::s2())
        .px(space::s8())
        .py(space::s4())
        .rounded(radius::groove())
        .when(over, |el| el.bg(look.fill.quiet))
        .child(face(shown, look))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(name, look.ink.primary))
                .child(about),
        )
        .children(end)
        .into_any_element()
}

pub(super) fn downloads(
    s: &Shell,
    _: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let about = |said: &'static str| {
        words(said, look.ink.tertiary)
            .step(text::small())
            .figures()
            .into_any_element()
    };
    let coming = |shown, name: &'static str, part: f32, said: &'static str, id: &'static str| {
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(space::s8())
            .p(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8() + space::s2())
                    .child(face(shown, &look))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(words(name, look.ink.primary))
                            .child(about(said)),
                    )
                    .child(small(id, Sign::Pause, "Pause")),
            )
            .child(Progress::new(part))
    };
    let all = vec![
        find("Find a file", None, &look),
        div().h(space::s4()).into_any_element(),
        piece(&look)
            .child(coming(
                Err(Sign::Film),
                "Opening night, uncut.mov",
                0.62,
                "1 min left, 312 of 504 MB",
                "pause-1",
            ))
            .into_any_element(),
        group("Today", 0, None, &look),
        file(
            Err(Sign::Pdf),
            "Proofs, second round.pdf",
            about("4.2 MB from Gmail"),
            vec![small("show", Sign::Folder, "Show in its folder").into_any_element()],
            true,
            &look,
        ),
        file(
            Ok("lisbon"),
            "Map of the quarters.jpg",
            about("2.8 MB from Wikivoyage"),
            vec![],
            false,
            &look,
        ),
        file(
            Err(Sign::File),
            "Fonts for the cards.zip",
            words("Stopped at 40%", look.status.bad.text)
                .step(text::small())
                .into_any_element(),
            vec![Button::new("go-on-file", "Go on")
                .size(ButtonSize::Small)
                .into_any_element()],
            false,
            &look,
        ),
        group("Yesterday", 0, None, &look),
        file(
            Err(Sign::Table),
            "Print costs.xlsx",
            about("38 KB from Gmail"),
            vec![],
            false,
            &look,
        ),
        file(
            Err(Sign::Pdf),
            "Invoice 2026-114.pdf",
            about("112 KB from Stripe"),
            vec![],
            false,
            &look,
        ),
        file(
            Ok("teenage"),
            "Poster draft.png",
            about("6.1 MB from Figma"),
            vec![],
            false,
            &look,
        ),
        file(
            Err(Sign::Music),
            "Voice of Mara.m4a",
            about("Not in its folder any more"),
            vec![],
            false,
            &look,
        ),
        group("Last week", 0, None, &look),
        file(
            Err(Sign::File),
            "zephium-notes.md",
            about("9 KB from GitHub"),
            vec![],
            false,
            &look,
        ),
        file(
            Err(Sign::Pdf),
            "Contract, signed.pdf",
            about("820 KB from Gmail"),
            vec![],
            false,
            &look,
        ),
    ];
    frame(s, named("Downloads", &look), all, &look)
}

fn mark(name: &str, side: Pixels, look: &Look) -> AnyElement {
    let bytes = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("assets/extensions/{name}.png")),
    );
    match bytes.ok().and_then(|b| media::decode(&b, 96)) {
        Some(picture) => img(Arc::new(picture))
            .flex_none()
            .size(side)
            .into_any_element(),
        None => Glyph::new(Sign::Extensions)
            .size(side)
            .color(look.ink.tertiary)
            .into_any_element(),
    }
}

fn added(
    icon: &'static str,
    name: &'static str,
    does: &'static str,
    (on, over): (bool, bool),
    look: &Look,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8() + space::s2())
        .h(size::table_row() + space::s2())
        .px(space::s8())
        .rounded(radius::groove())
        .when(over, |el| el.bg(look.fill.quiet))
        .child(
            div()
                .flex_none()
                .when(!on, |el| el.opacity(0.5))
                .child(mark(icon, size::app_icon() * 0.66, look)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(
                    name,
                    if on {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    },
                ))
                .child(words(does, look.ink.tertiary).step(text::small())),
        )
        .when(over, |el| el.child(Switch::new(icon, name, on)))
        .into_any_element()
}

pub(super) fn extensions(
    s: &Shell,
    _: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let row = |icon, name, does| added(icon, name, does, (true, false), &look);
    let all = vec![
        find("Find or add an extension", None, &look),
        group("On this page", 2, None, &look),
        added(
            "dark-reader",
            "Dark Reader",
            "Makes it dark",
            (true, true),
            &look,
        ),
        row("languagetool", "LanguageTool", "Reads what you write"),
        group("When you press them", 3, None, &look),
        row("bitwarden", "Bitwarden", "Fills in what you ask for"),
        row(
            "google-translate",
            "Google Translate",
            "Reads the page then",
        ),
        row(
            "notion-web-clipper",
            "Notion Web Clipper",
            "Reads the page then",
        ),
        group("On other pages", 1, None, &look),
        row("sponsorblock", "SponsorBlock", "Only on YouTube"),
        group("Off", 2, None, &look),
        added("onetab", "OneTab", "Reads nothing", (false, false), &look),
        added("vimium", "Vimium", "Reads nothing", (false, false), &look),
    ];
    frame(s, named("Extensions", &look), all, &look)
}

pub(super) fn extension(
    s: &Shell,
    _: Pixels,
    _: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let look = cx.look();
    let may = |lead: Sign, said: &'static str| {
        div()
            .flex()
            .flex_none()
            .gap(space::s8() + space::s2())
            .px(space::s8())
            .py(space::s4())
            .child(
                div()
                    .h(text::body().line)
                    .flex()
                    .items_center()
                    .child(sign(lead, true, &look)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(look.ink.secondary)
                    .child(said),
            )
            .into_any_element()
    };
    let pick = |name: &'static str, on: bool| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::menu_row())
            .px(space::s8())
            .rounded(radius::row())
            .when(on, |el| el.bg(look.fill.slip))
            .child(
                words(
                    name,
                    if on {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    },
                )
                .flex_1(),
            )
            .when(on, |el| {
                el.child(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_s())
                        .color(look.ink.primary),
                )
            })
            .into_any_element()
    };
    let head = back(
        "Extensions",
        vec![small("ext-more", Sign::More, "More").into_any_element()],
        &look,
    );
    let all = vec![
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .px(space::s8())
            .py(space::s12())
            .child(mark("dark-reader", size::app_icon(), &look))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().step(text::title()).child("Dark Reader"))
                    .child(words("Works on this page", look.ink.tertiary).step(text::small())),
            )
            .child(Switch::new("dark-reader-on", "Dark Reader", true))
            .into_any_element(),
        div()
            .flex()
            .flex_none()
            .gap(space::s6())
            .px(space::s8())
            .pb(space::s4())
            .child(Button::new("its-window", "Open its window").size(ButtonSize::Small))
            .child(
                Button::new("its-settings", "Its settings")
                    .kind(ButtonKind::Soft)
                    .size(ButtonSize::Small),
            )
            .into_any_element(),
        group("Where it works", 0, None, &look),
        pick("On every page", true),
        pick("Only where I say", false),
        pick("When I press it", false),
        group("What it may do", 0, None, &look),
        may(
            Sign::Show,
            "See and change the pages it works on, also what you type there",
        ),
        may(Sign::Page, "Know which page is in front"),
        may(Sign::File, "Keep its own settings on this Mac"),
        div().h(space::s8()).into_any_element(),
        div()
            .px(space::s2())
            .child(
                field(
                    sign(Sign::Delete, false, &look),
                    Some("Remove"),
                    false,
                    &look,
                )
                .justify_start(),
            )
            .into_any_element(),
    ];
    frame(s, head, all, &look)
}

/// The shelves in the card, while what stands on them is in the middle.
pub(super) fn places(s: &Shell, _: Pixels, _: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let look = cx.look();
    let entry = |lead: Sign, name: &'static str, count: usize, on: bool| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .h(size::row())
            .px(space::s8())
            .rounded(radius::row())
            .when(on, |el| el.bg(look.fill.slip))
            .child(Glyph::new(lead).color(look.ink.secondary))
            .child(words(name, if on { look.ink.primary } else { look.ink.name }).flex_1())
            .child(
                div()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(count.to_string()),
            )
            .into_any_element()
    };
    let mut all = vec![
        div().h(space::s4()).into_any_element(),
        entry(Sign::Bookmark, "All", 123, true),
        entry(Sign::Book, "Read later", 2, false),
        entry(Sign::Offline, "Gone from the web", 4, false),
        group(
            "Shelves",
            0,
            Some(small("new-shelf", Sign::Add, "New shelf").into_any_element()),
            &look,
        ),
    ];
    all.extend((0..SHELVES.len()).map(|i| shelf_row(i, false, &look)));
    frame(s, title("Bookmarks", &look), all, &look)
}
