//! Every control in every state, side by side.

use gpui::{
    div, px, AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement, Pixels,
    Render, SharedString, Styled, Window,
};
use gpui_component::input::InputState;

use crate::controls::*;
use crate::glyph::{Glyph, Sign};
use crate::material::{Lit, Reach, Relief};
use crate::tokens::{radius, size, space, text, ActiveLook, Step};

/// Seconds into its work at which the sheet catches everything that moves.
const CAUGHT: f32 = 0.2;

const NAME_W: Pixels = px(112.);
const NARROW: Pixels = px(152.);
const WIDE: Pixels = px(243.);

/// What the pointer and the keyboard change when the sheet is shown live.
#[derive(Clone, Copy)]
struct Live {
    on: bool,
    chosen: usize,
    value: f32,
}

pub struct Sheet {
    live: Live,
    fields: Vec<Entity<InputState>>,
    apps: Vec<AppIcon>,
}

impl Sheet {
    pub fn new(apps: Vec<AppIcon>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |value: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Workspace name")
                    .default_value(value)
            })
        };
        let mut fields = vec![
            field(""),
            field(""),
            field("Headphones"),
            field("Headphones"),
            field("Today"),
        ];
        for value in ["", "", "bose", "", ""] {
            fields.push(cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Find in workspace")
                    .default_value(value)
            }));
        }
        Self {
            live: Live {
                on: false,
                chosen: 0,
                value: 0.6,
            },
            fields,
            apps,
        }
    }
}

const STATES: [&str; 8] = [
    "Rest",
    "Hover",
    "Pressed",
    "Focus",
    "Disabled",
    "On",
    "Busy",
    "Small · Large",
];

fn label(words: impl Into<SharedString>, width: Pixels, strong: bool, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .flex_none()
        .w(width)
        .step(if strong { text::SMALL } else { text::CAPTION })
        .text_color(if strong {
            look.ink.secondary
        } else {
            look.ink.tertiary
        })
        .child(words.into())
        .into_any_element()
}

fn heads(names: &[&'static str], width: Pixels, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .h(space::S24)
        .child(div().flex_none().w(NAME_W))
        .children(names.iter().map(|n| label(*n, width, false, cx)))
        .into_any_element()
}

fn line(
    name: &'static str,
    width: Pixels,
    height: Pixels,
    cells: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .h(height)
        .child(label(name, NAME_W, true, cx))
        .children(cells.into_iter().map(|c| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::S8)
                .w(width)
                .child(c)
        }))
        .into_any_element()
}

fn pair(a: impl IntoElement, b: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(space::S8)
        .child(a)
        .child(b)
        .into_any_element()
}

fn none() -> AnyElement {
    div().into_any_element()
}

const POINTERS: [Pointer; 3] = [Pointer::Away, Pointer::Over, Pointer::Down];

/// Changes the live part of the sheet.
fn change<T: 'static>(
    cx: &Context<Sheet>,
    act: fn(&mut Live, T),
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let sheet = cx.weak_entity();
    move |value, _, cx| {
        // The sheet may be gone by the time a press arrives.
        let _ = sheet.update(cx, |sheet, cx| {
            act(&mut sheet.live, value);
            cx.notify();
        });
    }
}

/// A press that flips the live state.
fn flip(cx: &Context<Sheet>) -> impl Fn(&mut Window, &mut App) + 'static {
    let change = change(cx, |live, (): ()| live.on = !live.on);
    move |window, cx| change((), window, cx)
}

impl Sheet {
    fn buttons(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        const H: Pixels = px(46.);
        let mut out = vec![heads(&STATES, NARROW, cx)];
        for (name, kind, words, sign) in [
            ("Main", ButtonKind::Main, "Ask", None),
            ("Normal", ButtonKind::Normal, "Review", None),
            (
                "With an icon",
                ButtonKind::Normal,
                "Share",
                Some(Sign::Share),
            ),
            ("Quiet", ButtonKind::Quiet, "Not now", None),
            ("Danger", ButtonKind::Danger, "Delete", Some(Sign::Delete)),
        ] {
            let make = |state: &'static str| {
                let b = Button::new(format!("{name}-{state}"), words).kind(kind);
                match sign {
                    Some(sign) => b.sign(sign),
                    None => b,
                }
            };
            let mut cells: Vec<AnyElement> = POINTERS
                .iter()
                .zip(STATES)
                .map(|(p, s)| make(s).pointer(*p).on_press(flip(cx)).into_any_element())
                .collect();
            cells.push(make("focus").focused(true).into_any_element());
            cells.push(make("off").disabled(true).into_any_element());
            cells.push(if kind == ButtonKind::Normal || kind == ButtonKind::Quiet {
                make("on").on(true).into_any_element()
            } else {
                none()
            });
            cells.push(make("busy").busy(Some(CAUGHT)).into_any_element());
            let large = make("large").size(ButtonSize::Large);
            cells.push(pair(
                make("small").size(ButtonSize::Small),
                if kind == ButtonKind::Main {
                    large.keys("↩")
                } else {
                    large
                },
            ));
            out.push(line(name, NARROW, H, cells, cx));
        }
        for (name, kind, sign) in [
            ("Icon", ButtonKind::Normal, Sign::Add),
            ("Icon, quiet", ButtonKind::Quiet, Sign::Speak),
        ] {
            let make = |state: &'static str| {
                Button::icon(format!("{name}-{state}"), sign, "Add").kind(kind)
            };
            let mut cells: Vec<AnyElement> = POINTERS
                .iter()
                .zip(STATES)
                .map(|(p, s)| make(s).pointer(*p).into_any_element())
                .collect();
            cells.push(make("focus").focused(true).into_any_element());
            cells.push(make("off").disabled(true).into_any_element());
            cells.push(make("on").on(true).into_any_element());
            cells.push(make("busy").busy(Some(CAUGHT)).into_any_element());
            cells.push(pair(
                make("small").size(ButtonSize::Small),
                make("large").size(ButtonSize::Large),
            ));
            out.push(line(name, NARROW, H, cells, cx));
        }
        let send = |state: &'static str| {
            Button::icon(format!("send-{state}"), Sign::Send, "Send").kind(ButtonKind::Main)
        };
        let mut cells: Vec<AnyElement> = POINTERS
            .iter()
            .zip(STATES)
            .map(|(p, s)| send(s).pointer(*p).into_any_element())
            .collect();
        cells.push(send("focus").focused(true).into_any_element());
        cells.push(send("off").disabled(true).into_any_element());
        cells.push(none());
        cells.push(send("busy").busy(Some(CAUGHT)).into_any_element());
        cells.push(pair(
            send("small").size(ButtonSize::Small),
            send("large").size(ButtonSize::Large),
        ));
        out.push(line("Send", NARROW, H, cells, cx));
        let menu = |state: &'static str| {
            MenuButton::new(format!("menu-{state}"), "Shopping").sign(Sign::Shopping)
        };
        let mut cells: Vec<AnyElement> = POINTERS
            .iter()
            .zip(STATES)
            .map(|(p, s)| menu(s).pointer(*p).on_press(flip(cx)).into_any_element())
            .collect();
        cells.push(menu("focus").focused(true).into_any_element());
        cells.push(menu("off").disabled(true).into_any_element());
        cells.push(menu("open").open(true).into_any_element());
        cells.push(none());
        cells.push(
            MenuButton::new("menu-small", "41%")
                .size(ButtonSize::Small)
                .into_any_element(),
        );
        out.push(line("Opens a menu", NARROW, H, cells, cx));
        let split = |state: &'static str| SplitButton::new(format!("split-{state}"), "Open");
        out.push(line(
            "Split",
            NARROW,
            H,
            vec![
                split("rest")
                    .on_press(flip(cx), flip(cx))
                    .into_any_element(),
                split("hover").pointer(Pointer::Over).into_any_element(),
                split("pressed")
                    .pointer(Pointer::Down)
                    .on_more(true)
                    .into_any_element(),
                split("focus").focused(true).into_any_element(),
                split("off").disabled(true).into_any_element(),
                none(),
                none(),
                split("main").kind(ButtonKind::Main).into_any_element(),
            ],
            cx,
        ));
        out
    }

    fn small(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        const H: Pixels = px(42.);
        let mut out = vec![heads(
            &[
                "Rest",
                "Hover",
                "Pressed",
                "Focus",
                "Disabled",
                "On",
                "On, hover",
                "Other",
            ],
            NARROW,
            cx,
        )];
        let switch =
            |state: &'static str, on: bool| Switch::new(format!("switch-{state}"), "Blocking", on);
        out.push(line(
            "Switch",
            NARROW,
            H,
            vec![
                switch("rest", self.live.on)
                    .on_change(change(cx, |live, on| live.on = on))
                    .into_any_element(),
                switch("hover", false)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                switch("pressed", false)
                    .pointer(Pointer::Down)
                    .into_any_element(),
                switch("focus", true).focused(true).into_any_element(),
                switch("off", false).disabled(true).into_any_element(),
                switch("on", true).into_any_element(),
                switch("on-hover", true)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                switch("on-off", true).disabled(true).into_any_element(),
            ],
            cx,
        ));
        let check = |state: &'static str, on: Checked| {
            Check::new(format!("check-{state}"), "Over-ear only", on)
        };
        out.push(line(
            "Check",
            NARROW,
            H,
            vec![
                check(
                    "rest",
                    if self.live.on {
                        Checked::Yes
                    } else {
                        Checked::No
                    },
                )
                .on_change(change(cx, |live, on| live.on = on))
                .into_any_element(),
                check("hover", Checked::No)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                check("pressed", Checked::Yes)
                    .pointer(Pointer::Down)
                    .into_any_element(),
                check("focus", Checked::Yes)
                    .focused(true)
                    .into_any_element(),
                check("off", Checked::No).disabled(true).into_any_element(),
                check("on", Checked::Yes).into_any_element(),
                check("on-hover", Checked::Yes)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                check("some", Checked::Partly).into_any_element(),
            ],
            cx,
        ));
        let chip =
            |state: &'static str| Chip::new(format!("chip-{state}"), "Under $450").count("7");
        out.push(line(
            "Chip",
            NARROW,
            H,
            vec![
                chip("rest")
                    .on(self.live.on)
                    .on_press(flip(cx))
                    .into_any_element(),
                chip("hover").pointer(Pointer::Over).into_any_element(),
                chip("pressed").pointer(Pointer::Down).into_any_element(),
                chip("focus").focused(true).into_any_element(),
                chip("off").disabled(true).into_any_element(),
                chip("on").on(true).into_any_element(),
                Chip::new("chip-on-hover", "Wireless")
                    .on(true)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                Chip::new("chip-remove", "Receipt.pdf")
                    .sign(Sign::Pdf)
                    .removable()
                    .into_any_element(),
            ],
            cx,
        ));
        let tile = |i: usize| AppTile::new(self.apps[i].clone());
        out.push(line(
            "App, person",
            NARROW,
            px(50.),
            vec![
                tile(0).into_any_element(),
                tile(1).pointer(Pointer::Over).into_any_element(),
                tile(2).pointer(Pointer::Down).into_any_element(),
                tile(3).news(true).into_any_element(),
                none(),
                tile(4).open(true).into_any_element(),
                pair(
                    Avatar::new("Crynta"),
                    Avatar::new("Maya").size(size::CONTROL_M),
                ),
                none(),
            ],
            cx,
        ));
        out
    }

    fn wide(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![heads(
            &["Rest", "Hover", "Focus", "Disabled", "Other"],
            WIDE,
            cx,
        )];
        let seg = |state: &'static str, chosen: usize| {
            Segmented::new(
                format!("segmented-{state}"),
                "Where to look",
                vec![
                    Segment::new("Search").sign(Sign::Search),
                    Segment::new("Agent").sign(Sign::Agent),
                ],
                chosen,
            )
        };
        out.push(line(
            "Choice",
            WIDE,
            px(50.),
            vec![
                seg("rest", self.live.chosen)
                    .on_change(change(cx, |live, chosen| live.chosen = chosen))
                    .into_any_element(),
                seg("hover", 0)
                    .pointer(Pointer::Over)
                    .over(1)
                    .into_any_element(),
                seg("focus", 1).focused(true).into_any_element(),
                seg("off", 0).disabled(true).into_any_element(),
                Segmented::new(
                    "segmented-words",
                    "Period",
                    vec![
                        Segment::new("Day"),
                        Segment::new("Week"),
                        Segment::new("Month"),
                        Segment::new("Year"),
                    ],
                    1,
                )
                .into_any_element(),
            ],
            cx,
        ));
        let slide = |state: &'static str, value: f32| {
            Slider::new(format!("slider-{state}"), "Budget", value).width(px(200.))
        };
        out.push(line(
            "Slider",
            WIDE,
            px(44.),
            vec![
                slide("rest", self.live.value)
                    .on_change(change(cx, |live, value| live.value = value))
                    .into_any_element(),
                slide("hover", 0.6)
                    .pointer(Pointer::Over)
                    .into_any_element(),
                slide("focus", 0.35).focused(true).into_any_element(),
                slide("off", 0.6).disabled(true).into_any_element(),
                slide("none", 0.).into_any_element(),
            ],
            cx,
        ));
        let w = px(210.);
        let field = |i: usize| TextField::new(&self.fields[i], "Workspace name", w);
        out.push(line(
            "Text",
            WIDE,
            px(62.),
            vec![
                field(0).into_any_element(),
                field(1).pointer(Pointer::Over).into_any_element(),
                field(2).focused(true).into_any_element(),
                field(3).disabled(true).into_any_element(),
                field(4)
                    .error("Another workspace has this name")
                    .into_any_element(),
            ],
            cx,
        ));
        let find = |i: usize| SearchField::field(&self.fields[i], "Find", "⌘F", w);
        out.push(line(
            "Search",
            WIDE,
            px(50.),
            vec![
                find(5).into_any_element(),
                find(6).pointer(Pointer::Over).into_any_element(),
                find(7).focused(true).into_any_element(),
                find(8).disabled(true).into_any_element(),
                none(),
            ],
            cx,
        ));
        let tab = |state: &'static str| {
            TabRow::new(format!("tab-{state}"), "Headphones").sign(Sign::Headphones)
        };
        let hold = |row: TabRow| div().w(px(220.)).child(row).into_any_element();
        out.push(line(
            "Workspace",
            WIDE,
            px(40.),
            vec![
                hold(
                    tab("rest")
                        .end("12")
                        .chosen(self.live.on)
                        .on_press(flip(cx)),
                ),
                hold(
                    tab("hover").pointer(Pointer::Over).action(
                        Button::icon("tab-more", Sign::More, "More").size(ButtonSize::Small),
                    ),
                ),
                hold(tab("focus").focused(true).end("12")),
                hold(tab("off").disabled(true)),
                hold(tab("chosen").chosen(true).end("12")),
            ],
            cx,
        ));
        out.push(line(
            "In the outline",
            WIDE,
            px(40.),
            vec![
                hold(
                    TabRow::new("o1", "Reviews")
                        .group(false)
                        .sign(Sign::Folder)
                        .end("6"),
                ),
                hold(
                    TabRow::new("o2", "Checking prices")
                        .run(RunState::Working(CAUGHT))
                        .end("0:42"),
                ),
                hold(TabRow::new("o3", "Ask about the return").run(RunState::Waiting)),
                hold(TabRow::new("o4", "Read 6 reviews").run(RunState::Done)),
                hold(TabRow::new("o5", "Book the seat").run(RunState::Failed)),
            ],
            cx,
        ));
        out
    }

    fn rows(&self, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let row = |state: &'static str, name: &'static str, detail: &'static str| {
            ListRow::new(format!("row-{state}"), name).detail(detail)
        };
        let more = || Button::icon("row-more", Sign::More, "More").size(ButtonSize::Small);
        let panel = |width: Pixels| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(width)
                .gap(space::S2)
                .p(space::S6)
                .bg(look.tone.raised)
                .shadow(look.shadow(crate::tokens::Depth::Card))
                .lit(radius::CARD, look.edge(Relief::Raised, Reach::Panel))
        };
        let tasks = panel(px(490.))
            .child(
                row("rest", "Return the old pair", "Amazon, by 30 December")
                    .lead(Check::new("t1", "Done", Checked::No).bare())
                    .on_press(flip(cx))
                    .end(Badge::new("12 days", Tone::Plain)),
            )
            .child(
                row("hover", "Pick headphones for the flight", "Headphones")
                    .lead(Check::new("t2", "Done", Checked::No).bare())
                    .pointer(Pointer::Over)
                    .action(
                        Button::icon("row-ask", Sign::Agent, "Give to an agent")
                            .size(ButtonSize::Small),
                    )
                    .action(more())
                    .end(Badge::new("Today", Tone::Wait)),
            )
            .child(
                row("chosen", "Check prices every morning", "Agent")
                    .lead(RunMark::new(RunState::Working(CAUGHT)).size(size::ICON_M))
                    .chosen(true)
                    .end(KeyHint("↩".into())),
            )
            .child(
                row("focus", "Book seats 14A and 14B", "Tokyo in January")
                    .lead(Check::new("t4", "Done", Checked::No).bare())
                    .focused(true)
                    .end(Badge::new("Friday", Tone::Plain)),
            )
            .child(
                row("off", "Renew the passport", "Waiting for the office")
                    .lead(Check::new("t5", "Done", Checked::Yes).bare())
                    .disabled(true),
            );
        let badges = div()
            .flex()
            .flex_wrap()
            .gap(space::S8)
            .child(Badge::new("Best fit", Tone::Accent))
            .child(Badge::new("Done", Tone::Good).dot())
            .child(Badge::new("Needs you", Tone::Wait).dot())
            .child(Badge::new("Failed", Tone::Bad).dot())
            .child(Badge::new("Draft", Tone::Plain));
        let marks = div().flex().flex_wrap().gap(space::S16).children(
            [
                RunState::Starting,
                RunState::Working(CAUGHT),
                RunState::Waiting,
                RunState::Stopped,
                RunState::Failed,
                RunState::Done,
            ]
            .map(|state| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .step(text::SMALL)
                    .text_color(look.ink.secondary)
                    .child(RunMark::new(state).size(size::ICON_M))
                    .child(state.word())
            }),
        );
        let keys = div()
            .flex()
            .gap(space::S12)
            .child(KeyHint("⌘L".into()))
            .child(KeyHint("⌃⇧⌘T".into()))
            .child(KeyHint("Tab".into()))
            .child(KeyHint("↩".into()));
        let bars = div()
            .flex()
            .flex_col()
            .gap(space::S12)
            .w(px(220.))
            .child(Progress::new(0.62))
            .child(Progress::new(0.3).tone(Tone::Accent))
            .child(Progress::unknown(0.9));
        let tips = div()
            .flex()
            .gap(space::S12)
            .child(Tooltip::new("Add to the question").keys("⌘U"))
            .child(Tooltip::new("Read 6 pages"));
        let menu = Menu::new(px(264.))
            .group(vec![
                MenuItem::new("m1", "Open").sign(Sign::Open).keys("↩"),
                MenuItem::new("m2", "Open beside")
                    .sign(Sign::Beside)
                    .keys("⌥↩"),
            ])
            .titled(
                "Headphones",
                vec![
                    MenuItem::new("m3", "Ask about this")
                        .sign(Sign::Comment)
                        .keys("⌘J"),
                    MenuItem::new("m4", "Move to")
                        .sign(Sign::Folder)
                        .submenu()
                        .pointer(Pointer::Over),
                    MenuItem::new("m5", "Keep watching the price")
                        .sign(Sign::NeedsYou)
                        .ticked()
                        .on_press(flip(cx)),
                    MenuItem::new("m6", "Open on the phone")
                        .sign(Sign::Share)
                        .disabled(true),
                ],
            )
            .group(vec![MenuItem::new("m7", "Remove card")
                .sign(Sign::Delete)
                .keys("⌫")
                .danger()]);
        let sub = Menu::new(px(226.)).group(vec![
            MenuItem::new("s1", "Today").sign(Sign::Today),
            MenuItem::new("s2", "Tokyo in January")
                .sign(Sign::Trip)
                .pointer(Pointer::Over)
                .focused(true),
            MenuItem::new("s3", "GPUI video").sign(Sign::Film),
            MenuItem::new("s4", "New workspace")
                .sign(Sign::Add)
                .keys("⌘N"),
        ]);
        let part = |name: &'static str, body: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(space::S8)
                .child(label(name, px(200.), false, cx))
                .child(body)
        };
        div()
            .flex()
            .gap(space::S32)
            .child(part("List rows", tasks.into_any_element()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S24 - space::S4)
                    .w(px(326.))
                    .child(part("Badges", badges.into_any_element()))
                    .child(part("Runs", marks.into_any_element()))
                    .child(part("Progress", bars.into_any_element()))
                    .child(part("Keys", keys.into_any_element()))
                    .child(part("Help", tips.into_any_element())),
            )
            .child(part(
                "Menu and submenu",
                div()
                    .relative()
                    .child(menu)
                    .child(div().absolute().left(px(258.)).top(px(124.)).child(sub))
                    .into_any_element(),
            ))
            .into_any_element()
    }
}

/// Every icon, with the filled form a place wears while you are in it.
fn signs(cx: &App) -> AnyElement {
    let look = cx.look();
    let cell = |sign: Sign, filled: bool| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(size::CONTROL_L)
            .child(
                Glyph::new(sign)
                    .size(size::ICON_L)
                    .filled(filled)
                    .color(look.ink.primary),
            )
    };
    let places = Sign::ALL.iter().filter(|sign| sign.has_filled());
    let things = Sign::ALL.iter().filter(|sign| !sign.has_filled());
    let line = || div().flex().flex_wrap().gap_x(space::S16);
    div()
        .flex()
        .flex_col()
        .gap(space::S8)
        .child(label(
            "Places, and while you are in them",
            px(300.),
            false,
            cx,
        ))
        .child(line().children(places.clone().map(|sign| cell(*sign, false))))
        .child(line().children(places.map(|sign| cell(*sign, true))))
        .child(label("Things and actions", px(300.), false, cx))
        .child(line().children(things.map(|sign| cell(*sign, false))))
        .into_any_element()
}

/// The steps of the type ramp, in words that show their shapes.
fn steps(cx: &App) -> AnyElement {
    let look = cx.look();
    let line = |step: Step, words: &'static str| {
        div()
            .step(step)
            .text_color(look.ink.primary)
            .whitespace_nowrap()
            .child(words)
    };
    div()
        .flex()
        .flex_col()
        .gap(space::S8)
        .child(line(text::HEADING, "Take the Sony WH-1000XM6"))
        .child(line(text::TITLE, "What matters"))
        .child(line(
            text::READING,
            "It quiets a cabin as well as the Bose.",
        ))
        .child(line(text::LABEL, "Keep watching the price"))
        .child(line(text::BODY, "Twelve hours to Tokyo on 7 January"))
        .child(line(text::SMALL, "Reading 3 of 6 pages"))
        .child(line(text::CAPTION, "0:42"))
        .child(line(text::BODY, "cargo run --example look").font_family(text::CODE))
        .into_any_element()
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let panel = |parts: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .px(space::S24)
                .py(space::S16)
                .bg(look.tone.raised)
                .lit(radius::WINDOW, look.edge(Relief::Raised, Reach::Panel))
                .children(parts)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(space::S16)
            .p(space::S24)
            .bg(look.tone.well)
            .child(panel(self.buttons(cx)))
            .child(panel(self.small(cx)))
            .child(panel(self.wide(cx)))
            .child(div().px(space::S24).py(space::S8).child(self.rows(cx)))
            .child(
                div()
                    .flex()
                    .gap(space::S16)
                    .child(panel(vec![signs(cx)]).w(px(800.)))
                    .child(panel(vec![steps(cx)]).flex_1()),
            )
    }
}
