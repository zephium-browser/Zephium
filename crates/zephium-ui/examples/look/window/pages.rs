//! Web pages for the cards, drawn as vectors so they stay sharp at any card
//! size. They are content, so their colours and sizes are their own.

use std::fmt::Write as _;

/// The size every page is laid out at.
pub const WIDTH: f32 = 1200.;
pub const HEIGHT: f32 = 760.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Sony,
    Bose,
    Sennheiser,
    Review,
    Video,
    Thread,
    Guide,
    Ticket,
}

impl Page {
    pub const ALL: [Self; 8] = [
        Self::Sony,
        Self::Bose,
        Self::Sennheiser,
        Self::Review,
        Self::Video,
        Self::Thread,
        Self::Guide,
        Self::Ticket,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Sony => "Sony WH-1000XM6",
            Self::Bose => "Bose QuietComfort Ultra",
            Self::Sennheiser => "Sennheiser Momentum 4",
            Self::Review => "Best headphones for travel",
            Self::Video => "XM6 against QC Ultra",
            Self::Thread => "Anyone fly with glasses?",
            Self::Guide => "The case for the window seat",
            Self::Ticket => "Flight to Tokyo.pdf",
        }
    }

    pub fn site(self) -> &'static str {
        match self {
            Self::Sony => "electronics.sony.com",
            Self::Bose => "bose.com",
            Self::Sennheiser => "sennheiser-hearing.com",
            Self::Review => "rtings.com",
            Self::Video => "youtube.com",
            Self::Thread => "reddit.com",
            Self::Guide => "slowtravel.com",
            Self::Ticket => "PDF",
        }
    }

    /// Letter, background and ink of the site's icon.
    fn mark(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Sony => ("S", "#2c2f33", "#ffffff"),
            Self::Bose => ("B", "#f3f1ec", "#111111"),
            Self::Sennheiser => ("S", "#0b4ea2", "#ffffff"),
            Self::Review => ("R", "#1f7a5c", "#ffffff"),
            Self::Video => ("▶", "#e62117", "#ffffff"),
            Self::Thread => ("r", "#f0501c", "#ffffff"),
            Self::Guide => ("S", "#2f6ea8", "#ffffff"),
            Self::Ticket => ("", "#c8423a", "#ffffff"),
        }
    }

    pub fn icon(self) -> String {
        let (letter, ground, ink) = self.mark();
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="{ground}"/><text x="16" y="23" font-family="Helvetica Neue, Segoe UI" font-size="20" font-weight="700" text-anchor="middle" fill="{ink}">{letter}</text></svg>"##
        )
    }

    pub fn drawing(self) -> String {
        match self {
            Self::Sony => sony(),
            Self::Bose => bose(),
            Self::Sennheiser => sennheiser(),
            Self::Review => review(),
            Self::Video => video(),
            Self::Thread => thread(),
            Self::Guide => guide(),
            Self::Ticket => ticket(),
        }
    }

    /// The headphones of a product page on their own.
    pub fn product(self) -> Option<String> {
        let shade = match self {
            Self::Sony => Shade::BLACK,
            Self::Bose => Shade::SAND,
            Self::Sennheiser => Shade::DENIM,
            _ => return None,
        };
        Some(sheet(
            200.,
            200.,
            &format!(
                r##"<rect width="200" height="200" fill="#eceae7"/>{}"##,
                headphones(100., 102., 0.82, shade)
            ),
        ))
    }
}

fn sheet(w: f32, h: f32, body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>"##
    )
}

fn page(body: &str) -> String {
    sheet(WIDTH, HEIGHT, body)
}

struct Line<'a> {
    at: (f32, f32),
    size: f32,
    weight: u16,
    ink: &'a str,
    words: &'a str,
}

const SANS: &str = "Helvetica Neue, Segoe UI";
const SERIF: &str = "Georgia";

fn set(out: &mut String, face: &str, line: Line<'_>) {
    let Line {
        at: (x, y),
        size,
        weight,
        ink,
        words,
    } = line;
    let words = words.replace('&', "&amp;");
    let _ = write!(
        out,
        r##"<text x="{x}" y="{y}" font-family="{face}" font-size="{size}" font-weight="{weight}" fill="{ink}">{words}</text>"##
    );
}

fn say(out: &mut String, x: f32, y: f32, size: f32, weight: u16, ink: &str, words: &str) {
    set(
        out,
        SANS,
        Line {
            at: (x, y),
            size,
            weight,
            ink,
            words,
        },
    );
}

#[derive(Clone, Copy)]
struct Shade {
    lit: &'static str,
    body: &'static str,
    deep: &'static str,
    pad: &'static str,
}

impl Shade {
    const BLACK: Self = Self {
        lit: "#5b5d61",
        body: "#2b2c2f",
        deep: "#131416",
        pad: "#1b1c1e",
    };
    const SAND: Self = Self {
        lit: "#f6efe4",
        body: "#d9cdbb",
        deep: "#a99a85",
        pad: "#8d7f6c",
    };
    const DENIM: Self = Self {
        lit: "#7f93a8",
        body: "#4a5c70",
        deep: "#27333f",
        pad: "#222a33",
    };
}

/// A pair of over-ear headphones seen a little from the side, 200 wide.
fn headphones(x: f32, y: f32, scale: f32, shade: Shade) -> String {
    let Shade {
        lit,
        body,
        deep,
        pad,
    } = shade;
    let id = body.trim_start_matches('#');
    format!(
        r##"<defs>
<linearGradient id="cup{id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{lit}"/><stop offset=".42" stop-color="{body}"/><stop offset="1" stop-color="{deep}"/></linearGradient>
<linearGradient id="band{id}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{body}"/><stop offset=".34" stop-color="{lit}"/><stop offset=".62" stop-color="{body}"/><stop offset="1" stop-color="{deep}"/></linearGradient>
<linearGradient id="pad{id}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{deep}"/><stop offset="1" stop-color="{pad}"/></linearGradient>
<filter id="soft{id}" x="-50%" y="-200%" width="200%" height="500%"><feGaussianBlur stdDeviation="7"/></filter></defs>
<g transform="translate({x} {y}) scale({scale}) translate(-100 -100)">
<ellipse cx="102" cy="190" rx="76" ry="7" fill="#000" opacity=".28" filter="url(#soft{id})"/>
<path d="M38 112 C30 14 170 14 162 112" fill="none" stroke="{pad}" stroke-width="17" stroke-linecap="round"/>
<path d="M33 108 C27 2 173 2 167 108" fill="none" stroke="url(#band{id})" stroke-width="10" stroke-linecap="round"/>
<path d="M44 54 C62 22 106 16 132 32" fill="none" stroke="#fff" stroke-opacity=".28" stroke-width="2" stroke-linecap="round"/>
<path d="M33 96 L31 124 M167 96 L169 124" stroke="{lit}" stroke-width="5" stroke-linecap="round"/>
<g transform="rotate(7 44 138)"><rect x="46" y="98" width="27" height="82" rx="13" fill="url(#pad{id})"/><rect x="15" y="94" width="42" height="90" rx="21" fill="url(#cup{id})"/><path d="M23 116 C23 104 29 99 36 99" fill="none" stroke="#fff" stroke-opacity=".35" stroke-width="2" stroke-linecap="round"/></g>
<g transform="rotate(-7 156 138)"><rect x="127" y="98" width="27" height="82" rx="13" fill="url(#pad{id})"/><rect x="143" y="94" width="42" height="90" rx="21" fill="url(#cup{id})"/></g>
</g>"##
    )
}

fn sony() -> String {
    let mut b = String::from(
        r##"<rect width="1200" height="760" fill="#fff"/><rect width="1200" height="58" fill="#0c0d0e"/>
<rect x="48" y="112" width="600" height="528" rx="6" fill="#eeeff1"/>"##,
    );
    set(
        &mut b,
        SERIF,
        Line {
            at: (48., 39.),
            size: 26.,
            weight: 700,
            ink: "#fff",
            words: "SONY",
        },
    );
    for (x, w) in [
        (190., "Headphones"),
        (320., "Cameras"),
        (430., "TVs"),
        (500., "Audio"),
        (586., "Offers"),
    ] {
        say(&mut b, x, 36., 16., 400, "#d7d9dc", w);
    }
    say(&mut b, 1066., 36., 16., 400, "#d7d9dc", "Cart (1)");
    say(
        &mut b,
        48.,
        92.,
        14.,
        400,
        "#6d7176",
        "Audio  /  Headphones  /  Over-ear",
    );
    b += &headphones(348., 382., 2.15, Shade::BLACK);
    for i in 0..5 {
        let x = 48. + i as f32 * 92.;
        let ring = if i == 0 { "#111" } else { "#eeeff1" };
        let _ = write!(
            b,
            r##"<rect x="{x}" y="656" width="80" height="80" rx="5" fill="#eeeff1" stroke="{ring}" stroke-width="2"/>"##
        );
        b += &headphones(x + 40., 697., 0.29, Shade::BLACK);
    }
    say(&mut b, 700., 136., 15., 500, "#b5542a", "New");
    say(&mut b, 700., 182., 38., 700, "#111315", "WH-1000XM6");
    say(
        &mut b,
        700.,
        218.,
        19.,
        400,
        "#44484d",
        "Wireless noise cancelling headphones",
    );
    say(&mut b, 700., 254., 18., 400, "#e39a14", "★★★★★");
    say(
        &mut b,
        802.,
        253.,
        16.,
        400,
        "#6d7176",
        "4.6  (2,184 reviews)",
    );
    say(&mut b, 700., 316., 34., 700, "#111315", "$449.99");
    say(
        &mut b,
        700.,
        344.,
        15.,
        400,
        "#6d7176",
        "or 12 payments of $37.50",
    );
    say(&mut b, 700., 392., 16., 600, "#111315", "Color: Black");
    for (i, c) in ["#1d1e20", "#dcd8d0", "#2b3d5b"].iter().enumerate() {
        let x = 718. + i as f32 * 50.;
        let ring = if i == 0 { "#111" } else { "#d5d8db" };
        let _ = write!(
            b,
            r##"<circle cx="{x}" cy="424" r="16" fill="{c}"/><circle cx="{x}" cy="424" r="20" fill="none" stroke="{ring}" stroke-width="2"/>"##
        );
    }
    b += r##"<rect x="700" y="470" width="452" height="56" rx="28" fill="#111315"/>"##;
    say(&mut b, 874., 505., 18., 600, "#fff", "Add to cart");
    for (i, w) in [
        "Free delivery by Saturday, 20 December",
        "254 g, folds flat into a magnetic case",
        "30 hours with noise cancelling on",
        "Pads press less on glasses than before",
    ]
    .iter()
    .enumerate()
    {
        let y = 578. + i as f32 * 38.;
        let _ = write!(
            b,
            r##"<circle cx="708" cy="{}" r="4" fill="#111315"/>"##,
            y - 6.
        );
        say(&mut b, 728., y, 17., 400, "#2d3135", w);
    }
    page(&b)
}

fn bose() -> String {
    let mut b = String::from(
        r##"<defs><linearGradient id="room" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#d8c9b4"/><stop offset="1" stop-color="#a68f74"/></linearGradient></defs>
<rect width="1200" height="760" fill="#fff"/><rect y="64" width="1200" height="500" fill="url(#room)"/>"##,
    );
    say(&mut b, 48., 43., 28., 800, "#111", "BOSE");
    for (x, w) in [
        (470., "Headphones"),
        (590., "Earbuds"),
        (684., "Speakers"),
        (784., "Outlet"),
    ] {
        say(&mut b, x, 40., 16., 500, "#222", w);
    }
    b += &headphones(856., 318., 2.2, Shade::SAND);
    say(&mut b, 72., 206., 18., 500, "#4b3d2d", "2nd Gen");
    say(&mut b, 72., 264., 52., 700, "#1c1610", "QuietComfort Ultra");
    say(&mut b, 72., 320., 52., 700, "#1c1610", "Headphones");
    say(
        &mut b,
        72.,
        368.,
        21.,
        400,
        "#3b3024",
        "Deeper quiet for the longest flights.",
    );
    b += r##"<rect x="72" y="410" width="206" height="56" rx="28" fill="#15110c"/>"##;
    say(&mut b, 112., 445., 18., 600, "#fff", "Shop for $449");
    say(&mut b, 310., 445., 18., 500, "#1c1610", "Compare models");
    for (i, (head, words)) in [
        ("Up to 30 hours", "24 hours with Immersive Audio"),
        ("About 250 grams", "Soft pads, light hold"),
        ("90-day trial", "Free returns"),
    ]
    .iter()
    .enumerate()
    {
        let x = 72. + i as f32 * 372.;
        say(&mut b, x, 634., 24., 700, "#111", head);
        say(&mut b, x, 666., 17., 400, "#666", words);
    }
    page(&b)
}

fn sennheiser() -> String {
    let mut b = String::from(
        r##"<defs><radialGradient id="stage" cx=".5" cy=".45" r=".7"><stop offset="0" stop-color="#4b5a68"/><stop offset="1" stop-color="#171c21"/></radialGradient></defs>
<rect width="1200" height="760" fill="url(#stage)"/>"##,
    );
    say(&mut b, 48., 48., 20., 600, "#fff", "SENNHEISER");
    for (x, w) in [
        (820., "Headphones"),
        (950., "Soundbars"),
        (1066., "Support"),
    ] {
        say(&mut b, x, 47., 16., 400, "#c9d2da", w);
    }
    b += &headphones(600., 350., 2.25, Shade::DENIM);
    say(&mut b, 372., 148., 50., 300, "#fff", "MOMENTUM 4 Wireless");
    say(
        &mut b,
        452.,
        650.,
        24.,
        400,
        "#e6ebef",
        "60 hours on one charge",
    );
    b += r##"<rect x="488" y="678" width="224" height="50" rx="4" fill="#fff"/>"##;
    say(&mut b, 534., 710., 18., 600, "#171c21", "Buy for $379.95");
    page(&b)
}

fn review() -> String {
    let mut b = String::from(
        r##"<rect width="1200" height="760" fill="#fff"/><rect width="1200" height="56" fill="#1f7a5c"/>"##,
    );
    say(&mut b, 48., 37., 24., 800, "#fff", "RTINGS.com");
    for (x, w) in [
        (260., "TV"),
        (320., "Headphones"),
        (452., "Monitor"),
        (550., "Mouse"),
    ] {
        say(&mut b, x, 36., 16., 500, "#d9ede6", w);
    }
    say(
        &mut b,
        48.,
        122.,
        40.,
        700,
        "#17211d",
        "The best headphones for travel",
    );
    say(
        &mut b,
        48.,
        158.,
        17.,
        400,
        "#6a756f",
        "Updated 11 December 2026.  72 pairs bought and tested",
    );
    b += r##"<rect x="48" y="190" width="470" height="350" rx="6" fill="#e9eeeb"/>"##;
    b += &headphones(170., 366., 1.15, Shade::BLACK);
    b += &headphones(392., 366., 1.15, Shade::SAND);
    for (i, w) in [
        "Both cut the low rumble of a cabin almost completely.",
        "With glasses on, the Sony keeps its seal a little better,",
        "because its pads are softer at the temple.",
        "Over a whole night the Bose presses the least.",
    ]
    .iter()
    .enumerate()
    {
        say(&mut b, 48., 586. + i as f32 * 32., 19., 400, "#2a332f", w);
    }
    say(&mut b, 570., 218., 17., 700, "#17211d", "Noise cancelling");
    let rows = [
        ("Sony WH-1000XM6", 0.91, "9.1", "#1f9d6b"),
        ("Bose QC Ultra 2nd Gen", 0.9, "9.0", "#1f9d6b"),
        ("Apple AirPods Max", 0.84, "8.4", "#58a846"),
        ("Sennheiser Momentum 4", 0.77, "7.7", "#8fa935"),
        ("Sonos Ace", 0.79, "7.9", "#8fa935"),
    ];
    for (g, head) in [(0., ""), (268., "Comfort with glasses")] {
        if !head.is_empty() {
            say(&mut b, 570., 218. + g, 17., 700, "#17211d", head);
        }
        for (i, (name, part, score, ink)) in rows.iter().enumerate() {
            let y = 252. + g + i as f32 * 42.;
            let w = 260. * (part - if g > 0. { 0.06 * i as f32 } else { 0. });
            say(&mut b, 570., y, 16., 400, "#2a332f", name);
            let _ = write!(
                b,
                r##"<rect x="800" y="{0}" width="260" height="14" rx="7" fill="#e6ebe8"/><rect x="800" y="{0}" width="{w}" height="14" rx="7" fill="{ink}"/>"##,
                y - 13.
            );
            say(&mut b, 1086., y, 17., 700, "#17211d", score);
        }
    }
    page(&b)
}

fn video() -> String {
    let mut b = String::from(
        r##"<defs><linearGradient id="set" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#e0b27a"/><stop offset=".55" stop-color="#9c5b3c"/><stop offset="1" stop-color="#3a2a2a"/></linearGradient></defs>
<rect width="1200" height="760" fill="#fff"/><rect x="36" y="20" width="36" height="25" rx="7" fill="#e62117"/><path d="M50 26 l10 6.5 l-10 6.5z" fill="#fff"/>
<rect x="36" y="74" width="770" height="434" rx="14" fill="url(#set)"/>"##,
    );
    say(&mut b, 80., 41., 22., 700, "#111", "YouTube");
    b += r##"<rect x="360" y="16" width="420" height="36" rx="18" fill="#f3f3f3"/>"##;
    say(
        &mut b,
        382.,
        40.,
        16.,
        400,
        "#555",
        "xm6 vs qc ultra glasses",
    );
    b += &headphones(270., 292., 1.6, Shade::BLACK);
    b += &headphones(576., 292., 1.6, Shade::SAND);
    b += r##"<circle cx="421" cy="291" r="38" fill="#000" opacity=".55"/><path d="M410 272 l30 19 l-30 19z" fill="#fff"/>
<rect x="56" y="486" width="730" height="4" rx="2" fill="#fff" opacity=".4"/><rect x="56" y="486" width="236" height="4" rx="2" fill="#e62117"/>"##;
    say(
        &mut b,
        36.,
        548.,
        25.,
        700,
        "#111",
        "Sony XM6 or Bose Ultra 2: ten hours in the air with both",
    );
    b += r##"<circle cx="58" cy="594" r="22" fill="#37566b"/>"##;
    say(&mut b, 92., 590., 17., 600, "#111", "Two Seats Back");
    say(&mut b, 92., 611., 14., 400, "#666", "412K subscribers");
    b += r##"<rect x="262" y="574" width="112" height="40" rx="20" fill="#111"/><rect x="36" y="636" width="770" height="100" rx="12" fill="#f3f3f3"/>"##;
    say(&mut b, 284., 600., 16., 600, "#fff", "Subscribe");
    say(
        &mut b,
        54.,
        668.,
        16.,
        600,
        "#111",
        "183K views  2 weeks ago",
    );
    say(
        &mut b,
        54.,
        696.,
        16.,
        400,
        "#333",
        "Glasses test starts at 6:12. Weight, seal and how hot they get on a night flight.",
    );
    for (i, (t, c, s)) in [
        ("What I pack for long haul", "#6f8fa5", "Two Seats Back"),
        ("Momentum 4, two years on", "#3f4c58", "Plain Audio"),
        ("How noise cancelling works", "#c9a46a", "Signal Path"),
        ("Glasses and ear pads", "#7d8f6a", "The Fit Lab"),
        ("Cabin noise, measured", "#a06a5a", "Signal Path"),
    ]
    .iter()
    .enumerate()
    {
        let y = 74. + i as f32 * 132.;
        let _ = write!(
            b,
            r##"<rect x="836" y="{y}" width="164" height="104" rx="10" fill="{c}"/>"##
        );
        b += &headphones(
            918.,
            y + 54.,
            0.42,
            if i % 2 == 0 {
                Shade::SAND
            } else {
                Shade::BLACK
            },
        );
        say(&mut b, 1012., y + 22., 13.5, 600, "#111", t);
        say(&mut b, 1012., y + 44., 13., 400, "#666", s);
    }
    page(&b)
}

fn thread() -> String {
    let mut b = String::from(
        r##"<rect width="1200" height="760" fill="#fff"/><circle cx="58" cy="34" r="17" fill="#f0501c"/>"##,
    );
    say(&mut b, 86., 42., 22., 700, "#111", "reddit");
    say(
        &mut b,
        120.,
        112.,
        15.,
        600,
        "#333",
        "r/headphones    6 hr. ago",
    );
    say(
        &mut b,
        120.,
        156.,
        30.,
        700,
        "#111",
        "Anyone fly long haul with glasses on?",
    );
    for (i, w) in [
        "Eleven hours to Tokyo in January. My old pair leaks the moment I put my glasses on,",
        "and after three hours the arms dig into my head.",
    ]
    .iter()
    .enumerate()
    {
        say(&mut b, 120., 198. + i as f32 * 27., 18., 400, "#333", w);
    }
    let replies = [
        (
            "#4c7f9c",
            "windowseat_42",
            "318",
            [
                "XM6. Thin titanium frames, no leak that I can hear.",
                "The new pads give at the temple.",
            ],
            0.,
        ),
        (
            "#b5713a",
            "lowpass",
            "96",
            ["Same here, and they fold again, which the XM5 did not.", ""],
            44.,
        ),
        (
            "#6d8a4e",
            "rowena_k",
            "204",
            [
                "Bose if you want to forget they are there.",
                "Ten hours, no sore spots. Costs you some battery.",
            ],
            0.,
        ),
        (
            "#8a5b6c",
            "gatecheck",
            "57",
            ["Try both with your own glasses. Frames differ a lot.", ""],
            0.,
        ),
    ];
    let mut y = 290.;
    for (c, who, up, words, inset) in replies {
        let x = 120. + inset;
        let _ = write!(
            b,
            r##"<circle cx="{}" cy="{}" r="15" fill="{c}"/>"##,
            x + 15.,
            y - 5.
        );
        say(&mut b, x + 42., y, 16., 600, "#111", who);
        for (i, w) in words.iter().filter(|w| !w.is_empty()).enumerate() {
            say(
                &mut b,
                x + 42.,
                y + 30. + i as f32 * 25.,
                18.,
                400,
                "#333",
                w,
            );
        }
        let lines = words.iter().filter(|w| !w.is_empty()).count() as f32;
        say(
            &mut b,
            x + 42.,
            y + 34. + lines * 25.,
            15.,
            500,
            "#777",
            &format!("▲ {up}     Reply     Share"),
        );
        y += 70. + lines * 25.;
    }
    b += r##"<rect x="900" y="90" width="260" height="210" rx="14" fill="#f4f5f6"/>"##;
    say(&mut b, 922., 126., 18., 700, "#111", "r/headphones");
    say(
        &mut b,
        922.,
        156.,
        15.,
        400,
        "#555",
        "All about listening on your",
    );
    say(
        &mut b,
        922.,
        178.,
        15.,
        400,
        "#555",
        "own. Be kind, post photos.",
    );
    say(&mut b, 922., 224., 17., 700, "#111", "1.3M");
    say(&mut b, 922., 246., 14., 400, "#777", "members");
    page(&b)
}

fn guide() -> String {
    let sky = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/sky/day-source.png"
    );
    let mut b = format!(
        r##"<rect width="1200" height="760" fill="#fffdf9"/><svg x="0" y="60" width="1200" height="440" viewBox="0 190 1586 582"><image href="{sky}" width="1586" height="992"/></svg>"##
    );
    let serif = |b: &mut String, x: f32, y: f32, size: f32, weight: u16, ink: &str, words: &str| {
        set(
            b,
            SERIF,
            Line {
                at: (x, y),
                size,
                weight,
                ink,
                words,
            },
        )
    };
    serif(&mut b, 48., 42., 27., 700, "#1d1a18", "Slow Travel");
    for (x, w) in [
        (240., "Essays"),
        (326., "Trains"),
        (412., "Air"),
        (466., "Places"),
    ] {
        say(&mut b, x, 40., 16., 500, "#5b554f", w);
    }
    serif(
        &mut b,
        48.,
        572.,
        50.,
        700,
        "#1d1a18",
        "The case for the window seat",
    );
    for (i, w) in [
        "You give up the aisle and an easy way out. In return you get twelve hours of weather,",
        "the whole of Siberia if it is clear, and somewhere to put your head. Bring a coat to",
        "fold against the wall, and headphones that do not press.",
    ]
    .iter()
    .enumerate()
    {
        serif(&mut b, 48., 626. + i as f32 * 36., 24., 400, "#3d3733", w);
    }
    page(&b)
}

fn ticket() -> String {
    let mut b = String::from(r##"<rect width="1200" height="760" fill="#fff"/>"##);
    say(
        &mut b,
        90.,
        110.,
        34.,
        700,
        "#16233a",
        "Your flight to Tokyo",
    );
    say(
        &mut b,
        90.,
        150.,
        20.,
        400,
        "#5c6573",
        "Booking K7QP2M    2 passengers",
    );
    b += r##"<rect x="90" y="196" width="1020" height="226" rx="10" fill="#f1f4f8"/><path d="M330 312 H830" stroke="#9aa7b8" stroke-width="3" stroke-dasharray="2 12" stroke-linecap="round"/><path d="M584 296 l34 16 l-34 16 l7 -16z" fill="#16233a"/>"##;
    say(&mut b, 130., 324., 72., 700, "#16233a", "FRA");
    say(&mut b, 890., 324., 72., 700, "#16233a", "HND");
    say(&mut b, 130., 372., 22., 400, "#5c6573", "7 January, 13:40");
    say(&mut b, 890., 372., 22., 400, "#5c6573", "8 January, 10:20");
    say(&mut b, 520., 372., 22., 400, "#5c6573", "12 h 40 min");
    for (i, (k, v)) in [
        ("Seats", "14A and 14B"),
        ("Class", "Economy"),
        ("Bags", "2 x 23 kg, 2 x 8 kg"),
        ("Terminal", "1, gate on the day"),
    ]
    .iter()
    .enumerate()
    {
        let y = 490. + i as f32 * 54.;
        say(&mut b, 90., y, 22., 400, "#5c6573", k);
        say(&mut b, 330., y, 22., 600, "#16233a", v);
    }
    page(&b)
}

/// What stands behind the window in the pictures: a desktop out of focus, the
/// way the system shows it through the sidebar.
pub fn desktop(width: f32, height: f32, dark: bool) -> String {
    let (ground, a, b, c) = if dark {
        ("#2a363c", "#4c6a72", "#5b6468", "#20303a")
    } else {
        ("#c9d8da", "#93bcc4", "#ecd2ab", "#dfe9ea")
    };
    sheet(
        width,
        height,
        &format!(
            r##"<defs><filter id="far" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="90"/></filter></defs>
<rect width="{width}" height="{height}" fill="{ground}"/><g filter="url(#far)"><ellipse cx="40" cy="120" rx="260" ry="200" fill="{a}"/><ellipse cx="180" cy="620" rx="240" ry="190" fill="{b}"/><ellipse cx="60" cy="900" rx="260" ry="130" fill="{c}"/></g>"##
        ),
    )
}
