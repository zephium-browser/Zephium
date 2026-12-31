//! What stands where, for whatever was found: what it is, what is seen large,
//! what can be done with it at once, and what goes out from it. One rule reads
//! this from what is really there, so nothing is written for an example.
//! Pure: the same sheet always takes the same form.

use crate::answers::PanelKind;
use crate::part::Part;
use crate::sheet::{is_book, is_posts, Clip, Jump, Page, Sheet};
use crate::words::joined;
use url::Url;

/// What was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    /// Something that is used: a program, a service, a tool.
    App,
    Company,
    Film,
    Person,
    Music,
    Place,
    /// Something that is bought.
    Ware,
    Game,
    Book,
    /// A side that plays, or those it plays among.
    Team,
    /// Something with a price of its own that changes by the hour.
    Money,
    /// Known by its name, and by nothing else.
    Thing,
    /// A sum, a time, a measure: said at once.
    Answer,
    Word,
    /// Several of what was asked for, each a thing of its own.
    List,
    Question,
}

/// Something of the sheet, by its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    Page(usize),
    Clip(usize),
    Voice(usize),
    Shot(usize),
    Jump(usize),
    Ware(usize),
    Offer(usize),
    Event(usize),
    Person(usize),
    Ask(usize),
    Near(usize),
    Meet(usize),
    /// Where it goes on from here, by the turns of the form.
    Turn(usize),
    /// All of it, as one thing.
    Table(usize),
}

/// What goes out from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Those that were asked for, each a thing of its own to choose.
    Choice,
    /// The parts of its own place.
    Parts,
    Watch,
    /// Where it is seen, heard, played or bought.
    Where,
    Pictures,
    /// What people say of it.
    Say,
    /// Pages that tell more.
    Read,
    /// Those who are in it.
    Cast,
    News,
    /// What it makes and sells.
    Wares,
    /// Its places near by.
    Near,
    /// What is asked next of such a thing, already with its name.
    Turns,
    Asks,
    /// Who stands where, and who meets whom.
    Table,
    Meets,
}

/// All there is of one kind, which can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grow {
    Pages,
    Images,
    Videos,
    News,
    Places,
    Shops,
}

impl Grow {
    pub const ALL: [Self; 6] = [
        Self::Pages,
        Self::Images,
        Self::Videos,
        Self::News,
        Self::Places,
        Self::Shops,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Pages => "Pages",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::News => "News",
            Self::Places => "Places",
            Self::Shops => "Shops",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub kind: Kind,
    pub name: String,
    pub items: Vec<At>,
    /// There is more of it than what was found with it.
    pub grows: Option<Grow>,
    /// What somebody wrote, word for word, and which of the items it is.
    pub quote: Option<(At, String)>,
}

/// What a press does with the thing itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Open,
    /// It is there for this computer.
    Get,
    Play,
    /// The way to it on a map.
    Go,
    Buy,
    Listen,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub does: Does,
    pub at: At,
    pub words: String,
}

/// What is seen large.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Large {
    #[default]
    None,
    /// The picture its own place gives of itself, once that is known.
    Own,
    Shot(usize),
    Clip(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub sort: Sort,
    /// Its own page.
    pub own: Option<usize>,
    pub large: Large,
    /// What it is, in one line of short facts.
    pub line: Vec<String>,
    /// The same in a sentence or two.
    pub words: Option<String>,
    /// Which of the figures say how good or how much.
    pub figures: Vec<usize>,
    pub facts: Vec<(String, String)>,
    pub acts: Vec<Act>,
    /// Where else it speaks for itself, by its jumps.
    pub marks: Vec<usize>,
    pub branches: Vec<Branch>,
    /// What can be asked next: how it is called here, and the words.
    pub turns: Vec<(&'static str, String)>,
    /// Whose own picture stands large.
    pub shared: Option<usize>,
    /// The picture that stands there where that page gives none.
    pub instead: Option<usize>,
    /// The pages that may answer, the likeliest first. The first of them that
    /// says enough is read here. Only what is no thing by itself has these.
    pub reads: Vec<usize>,
}

/// Which computer it would be for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Computer {
    Mac,
    Windows,
}

impl Computer {
    pub fn here() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Mac
        }
    }

    /// Whether a text says it is for this one.
    pub(crate) fn is_named(self, text: &str) -> bool {
        says(text, self.words())
    }

    /// Whether it says for any at all, a phone too.
    pub(crate) fn says_any(text: &str) -> bool {
        const OTHERS: [&str; 5] = ["linux", "ios", "iphone", "ipad", "android"];
        Self::Mac.is_named(text) || Self::Windows.is_named(text) || says(text, &OTHERS)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Mac => "Mac",
            Self::Windows => "Windows",
        }
    }

    /// What a text names it by.
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Mac => &["mac", "macos", "osx", "macbook"],
            Self::Windows => &["windows", "win"],
        }
    }
}

const PLAYS: [&str; 5] = [
    "store.steampowered.com",
    "store.epicgames.com",
    "store.playstation.com",
    "xbox.com",
    "nintendo.com",
];
const APPS: [&str; 3] = ["play.google.com", "apps.apple.com", "apps.microsoft.com"];
const HEARD: [&str; 6] = [
    "open.spotify.com",
    "music.apple.com",
    "soundcloud.com",
    "bandcamp.com",
    "deezer.com",
    "tidal.com",
];
const MONEY: [&str; 9] = [
    "finance.yahoo.com",
    "google.com/finance",
    "tradingview.com",
    "coinmarketcap.com",
    "coingecko.com",
    "marketwatch.com",
    "investing.com",
    "stockanalysis.com",
    "robinhood.com",
];
const BOOKS: [&str; 3] = ["goodreads.com", "books.google.com", "lubimyczytac.pl"];
/// More of these are a list, and a list is what this is not.
const MOST: usize = 8;
/// So far down a page still answers as well as those above it.
const NEAR: usize = 7;
/// What somebody wrote is told word for word when it is this long.
const QUOTE: std::ops::RangeInclusive<usize> = 28..=150;

fn host(page: &Page) -> &str {
    let at = page.at.as_ref().and_then(Url::host_str).unwrap_or_default();
    at.strip_prefix("www.").unwrap_or(at)
}

fn on(page: &Page, sites: &[&str]) -> bool {
    let host = host(page);
    let is = |site: &str| host == site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.'));
    sites.iter().any(|site| is(site))
}

/// The first sentence of what somebody wrote, where it can stand alone.
pub fn sentence(text: &str) -> Option<String> {
    let text = text.trim();
    let mut end = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        if matches!(c, '.' | '!' | '?') && next.is_none_or(char::is_whitespace) {
            end = Some(i + c.len_utf8());
            break;
        }
    }
    let said = text[..end?].trim();
    let is_whole =
        !said.contains(['…', '|', '·', '{', '}', '<', '>', '=']) && !said.contains("...");
    let count = said.chars().count();
    let begins = said
        .chars()
        .next()
        .is_some_and(|c| c.is_uppercase() || c.is_numeric());
    (is_whole && begins && QUOTE.contains(&count)).then(|| said.to_owned())
}

/// Where people live, in the languages an encyclopedia is read in here.
const TOWNS: [&str; 20] = [
    "city",
    "capital",
    "town",
    "village",
    "municipality",
    "miasto",
    "stolica",
    "miejscowość",
    "wieś",
    "stadt",
    "hauptstadt",
    "gemeinde",
    "ville",
    "commune",
    "ciudad",
    "città",
    "cidade",
    "місто",
    "столиця",
    "město",
];
const PLACES: [&str; 26] = [
    "country",
    "island",
    "region",
    "river",
    "lake",
    "mountain",
    "tower",
    "castle",
    "museum",
    "park",
    "square",
    "bridge",
    "cathedral",
    "palace",
    "beach",
    "państwo",
    "wyspa",
    "rzeka",
    "jezioro",
    "zamek",
    "muzeum",
    "insel",
    "fluss",
    "schloss",
    "turm",
    "île",
];

/// Whether a page says of itself that it is the thing's own.
pub(crate) fn is_official(title: &str) -> bool {
    says(
        title,
        &[
            "official",
            "oficjalna",
            "offizielle",
            "officiel",
            "ufficiale",
        ],
    )
}

fn is_trailer(clip: &Clip) -> bool {
    says(&clip.title, &["trailer", "teaser", "zwiastun", "reveal"])
}

/// The longer side of a picture that can stand large.
const SHARP: u32 = 640;

/// How often a word of `all` is in what the thing is said to be.
fn says(about: &str, all: &[&str]) -> bool {
    let about = about.to_lowercase();
    let mut words = about.split(|c: char| !c.is_alphanumeric());
    words.any(|word| all.contains(&word))
}

impl Sort {
    pub fn of(sheet: &Sheet) -> Self {
        use PanelKind as P;
        let pages = &sheet.pages;
        let about = sheet.about.as_deref().unwrap_or_default();
        let on = |sites: &[&str]| pages.iter().any(|page| on(page, sites));
        let has_part = |names: &[&str]| {
            let is = |name: &str| says(name, names);
            sheet
                .jumps
                .iter()
                .any(|jump| jump.at.is_none() && is(&jump.name))
        };
        if sheet.is_word {
            return Self::Word;
        }
        if let Some(said) = &sheet.said {
            return match said.meanings.is_empty() {
                true => Self::Answer,
                false => Self::Word,
            };
        }
        if sheet.market.is_some() {
            return Self::Money;
        }
        if sheet.led > 0 && sheet.home.is_none() {
            return Self::List;
        }
        // What the first sentence calls it, "is a city in Poland".
        let first = sheet.words.as_deref().unwrap_or_default();
        let first = first.split(". ").next().unwrap_or_default();
        let called = |all: &[&str]| says(about, all) || about.is_empty() && says(first, all);
        if !sheet.tables.is_empty() || !sheet.meets.is_empty() && sheet.thing {
            return Self::Team;
        }
        let is_game = says(about, &["game", "videogame"]) || on(&PLAYS);
        match sheet.panel {
            Some(P::Movie | P::Show) => return Self::Film,
            Some(P::Person) => return Self::Person,
            Some(P::Music) => return Self::Music,
            Some(P::Place) => return Self::Place,
            Some(P::Sport) => return Self::Team,
            _ if is_game && sheet.thing => return Self::Game,
            Some(P::Company) => {
                // A house is known by what it makes, and a program by its house.
                return match has_part(&["download", "downloads", "install"]) || on(&APPS) {
                    true if sheet.led == 0 && sheet.wares.is_empty() => Self::App,
                    _ => Self::Company,
                };
            }
            _ => {}
        }
        if pages.iter().filter(|page| self::on(page, &MONEY)).count() > 1 {
            return Self::Money;
        }
        let fact = |names: &[&str]| sheet.facts.iter().any(|(name, _)| says(name, names));
        if says(about, &["book", "novel", "author"]) || on(&BOOKS) || fact(&["author", "pages"]) {
            return Self::Book;
        }
        let is_place = sheet.near.is_some() || fact(&["elevation", "population", "area"]);
        if is_place || sheet.thing && (called(&TOWNS) || called(&PLACES)) {
            return Self::Place;
        }
        // What several sell under this name is something to buy.
        let priced = pages.iter().filter(|page| page.price.is_some()).count();
        let named = |page: &&Page| joined(&page.title).contains(&joined(&sheet.name));
        let sold = pages.iter().filter(named).count() > 2 && priced > 0;
        if !sheet.offers.is_empty() || !sheet.official && (priced > 1 || sold) {
            return Self::Ware;
        }
        let used = [
            "software",
            "app",
            "application",
            "program",
            "tool",
            "framework",
            "website",
        ];
        if has_part(&[
            "download",
            "downloads",
            "install",
            "docs",
            "documentation",
            "pricing",
            "login",
        ]) || on(&APPS)
            || called(&used)
        {
            return match sheet.thing {
                true => Self::App,
                false => Self::Question,
            };
        }
        if sheet.thing && crate::answers::is_house(about) {
            return Self::Company;
        }
        match sheet.thing || sheet.official {
            true => Self::Thing,
            false => Self::Question,
        }
    }

    /// It is one thing, and no question or a choice of several.
    pub fn is_one(self) -> bool {
        !matches!(self, Self::Question | Self::List)
    }

    /// Its picture says more than its name.
    pub fn is_seen(self) -> bool {
        matches!(self, Self::Film | Self::Game | Self::Place)
    }

    /// What goes out from it, the most wanted first.
    fn order(self) -> &'static [Kind] {
        use Kind::*;
        match self {
            Self::App => &[Watch, Say, Parts, Read, Pictures, News, Asks],
            Self::Company => &[Parts, Wares, News, Turns, Pictures, Near, Watch, Read],
            Self::Film => &[Where, Pictures, Say, Cast, Watch, News],
            Self::Person => &[Pictures, Read, Watch, News, Say],
            Self::Music => &[Where, Watch, Read, Pictures, News],
            Self::Place => &[Pictures, Turns, Parts, Read, News, Watch, Near],
            Self::Ware => &[Where, Pictures, Watch, Read, Wares, Say],
            Self::Game => &[Where, Watch, Pictures, Read, News, Say],
            Self::Book => &[Where, Read, Watch, Pictures, Say],
            Self::Team => &[Table, Meets, News, Watch, Parts, Read, Pictures],
            Self::Money => &[News, Read, Watch, Asks],
            Self::Thing => &[Pictures, Watch, Read, Parts, News, Say],
            Self::Answer | Self::Word => &[Read, Watch, Asks],
            Self::List => &[Choice, Read, Watch, Asks],
            Self::Question => &[Read, Watch, Pictures, Wares, Say, Asks],
        }
    }
}

/// What a part goes by that its own page told of.
const GET: &str = "get ";

impl Sheet {
    /// Whether its own page says where it is had for this computer, and none
    /// of its parts does so far.
    pub fn lacks_gets(&self, told: &crate::Told, on: Computer) -> bool {
        let is_told = told.gets.iter().any(|(of, _)| of.is_none_or(|of| of == on));
        is_told && !self.jumps.iter().any(|jump| jump.id.starts_with(GET))
    }

    /// Takes that among its parts, in the place of what the engine has of it.
    pub fn take_gets(&mut self, told: &crate::Told, on: Computer) {
        let own = told.gets.iter().find(|(of, _)| *of == Some(on));
        let Some((of, url)) = own.or_else(|| told.gets.iter().find(|(of, _)| of.is_none())) else {
            return;
        };
        let get = Jump {
            id: format!("{GET}{url}"),
            name: match of {
                Some(on) => format!("Download for {}", on.name()),
                None => "Download".to_owned(),
            },
            note: None,
            url: url.clone(),
            at: None,
        };
        let thing = self.name.clone();
        let is_own = |jump: &&mut Jump| {
            let is_own = jump.at.is_none() && jump.note.is_none();
            is_own && Part::of(&jump.name, &thing) == Some(Part::Download)
        };
        match self.jumps.iter_mut().find(is_own) {
            Some(jump) => *jump = get,
            None => self.jumps.push(get),
        }
    }
}

/// The part of its own site where it is had for this computer, and never for
/// another. Where nobody says that it is for this one, there is none.
fn download(sheet: &Sheet, on: Computer) -> Option<(usize, String)> {
    let gets = |jump: &Jump| {
        let own = jump.at.is_none() && jump.note.is_none();
        // "Windows" alone is the part for Windows.
        let alone = on
            .words()
            .iter()
            .any(|word| jump.name.eq_ignore_ascii_case(word));
        own && (alone || Part::of(&jump.name, &sheet.name) == Some(Part::Download))
    };
    let every = [Computer::Mac, Computer::Windows];
    let names = |text: &str, on: Computer| says(text, on.words());
    let is_for = |text: &str| names(text, on) || !every.into_iter().any(|of| names(text, of));
    let own = sheet.jumps.iter();
    let i = own.enumerate().find(|(_, j)| gets(j) && is_for(&j.name))?.0;
    let pages = sheet.pages.iter();
    let pages = pages.flat_map(|page| [Some(&*page.title), page.text.as_deref()]);
    let facts = sheet.facts.iter().map(|(_, value)| Some(&**value));
    let jumps = sheet.jumps.iter().map(|jump| Some(&*jump.name));
    let words = [sheet.words.as_deref(), sheet.about.as_deref()].into_iter();
    let mut all = pages.chain(facts).chain(jumps).chain(words).flatten();
    let is_told = sheet.jumps[i].id.starts_with(GET);
    match all.any(|text| names(text, on)) {
        // Its own page leads to one for every computer.
        _ if is_told => Some((i, sheet.jumps[i].name.clone())),
        true => Some((i, format!("Download for {}", on.name()))),
        false => None,
    }
}

/// How many pages are tried for one that says enough.
const TRIED: usize = 3;

/// One of those that were asked for, rather than a page about them.
fn is_choice(page: &Page) -> bool {
    page.ask.is_some() || page.price.is_some()
}

/// Whether a title says that it is about several of a kind.
fn is_guide(title: &str) -> bool {
    const WORDS: [&str; 22] = [
        "best",
        "top",
        "guide",
        "where",
        "finest",
        "favorite",
        "najlepsze",
        "najlepszych",
        "ranking",
        "polecane",
        "gdzie",
        "besten",
        "beste",
        "meilleurs",
        "meilleures",
        "mejores",
        "migliori",
        "melhores",
        "nejlepší",
        "найкращі",
        "лучшие",
        "où",
    ];
    let mut words = title.split(|c: char| !c.is_alphanumeric());
    let is_count = |word: &str| word.parse::<u32>().is_ok_and(|n| (3..=101).contains(&n));
    words.any(|word| is_count(word) || WORDS.contains(&word.to_lowercase().as_str()))
}

/// The pages that may answer a question, each from another site. One that can
/// be read here goes before one of which only a few words are known.
fn reads(sheet: &Sheet) -> Vec<usize> {
    let says = |page: &Page| {
        !is_choice(page)
            && !page.is_story
            && !is_posts(&page.site)
            && (page.door.is_some() || page.text.as_deref().is_some_and(|text| text.len() > 60))
    };
    let mut all: Vec<(usize, &Page)> = sheet.pages.iter().enumerate().collect();
    // Of several that were asked for, the page of one of them is no answer.
    let is_about_all = |page: &Page| sheet.led == 0 || is_guide(&page.title);
    all.retain(|(_, page)| says(page) && is_about_all(page));
    let near = all.len().min(NEAR);
    all[..near].sort_by_key(|(_, page)| page.door.is_none());
    let mut sites: Vec<&str> = Vec::new();
    all.retain(|(_, page)| {
        let is_new = page.site.is_empty() || !sites.contains(&page.site.as_str());
        sites.push(&page.site);
        is_new
    });
    all.truncate(TRIED);
    all.into_iter().map(|(i, _)| i).collect()
}

impl Form {
    /// The page whose mark it goes by: what is used, who makes it and what has
    /// a place of its own are known by one, a person is not, nor a tower that
    /// is seen large.
    pub fn crest(&self) -> Option<usize> {
        let has = match self.sort {
            Sort::App | Sort::Company | Sort::Game | Sort::Thing => true,
            Sort::Place => !matches!(self.large, Large::Shot(_) | Large::Clip(_)),
            _ => false,
        };
        self.own.filter(|_| has)
    }

    pub fn of(sheet: &Sheet, on: Computer) -> Self {
        let sort = Sort::of(sheet);
        let host = |url: &Url| {
            let host = url.host_str()?;
            Some(host.trim_start_matches("www.").to_owned())
        };
        let home = sheet.home.as_ref().and_then(host);
        let is_home = |page: &Page| home.is_some() && page.at.as_ref().and_then(host) == home;
        // "tailwindcss.com" is the home of Tailwind, and what fans write about
        // a game is not the game's.
        let name = joined(&sheet.name);
        let is_named = |page: &Page| {
            let label = joined(self::host(page).split('.').next().unwrap_or_default());
            let is_whole = page
                .door
                .as_ref()
                .is_some_and(|door| door.url.path() == "/");
            let is_near = label.starts_with(&name) && label.len() <= name.len() + 5;
            is_whole && name.len() > 3 && is_near && joined(&page.title).starts_with(&name)
        };
        let is_of_fans = |page: &Page| self::host(page).contains("wiki");
        let own = match sheet.official {
            true => (!sheet.pages.is_empty()).then_some(0),
            false => sheet.pages.iter().position(is_home),
        };
        let own = own.filter(|own| sort != Sort::Game || !is_of_fans(&sheet.pages[*own]));
        let is_official = |page: &Page| {
            let is_front = page.door.as_ref().is_some_and(|door| {
                door.url.path().trim_matches('/').len() <= 5 && door.url.query().is_none()
            });
            is_front && !is_posts(&page.site) && self::is_official(&page.title)
        };
        let own = own.or_else(|| {
            let has_home = !matches!(
                sort,
                Sort::Question | Sort::List | Sort::Answer | Sort::Word | Sort::Ware
            );
            // Of somebody known others have a page of the name.
            let is_used = matches!(sort, Sort::App | Sort::Thing | Sort::Game | Sort::Company);
            let named = sheet.pages.iter().position(is_named).filter(|_| is_used);
            let first = sheet.pages.iter().take(NEAR).position(is_official);
            first.or(named).filter(|_| has_home)
        });
        let mut form = Self {
            sort,
            own: own.filter(|_| sort.is_one()),
            large: Large::None,
            line: Vec::new(),
            words: None,
            figures: Vec::new(),
            facts: Vec::new(),
            acts: Vec::new(),
            marks: Vec::new(),
            branches: Vec::new(),
            turns: Vec::new(),
            shared: None,
            instead: None,
            reads: Vec::new(),
        };
        let mut taken: Vec<At> = Vec::new();
        if !sort.is_one() {
            form.reads = reads(sheet);
        }
        form.look(sheet, &mut taken);
        form.tell(sheet);
        form.turn(sheet);
        form.act(sheet, on, &mut taken);
        let is_profile =
            |i: &usize| sheet.jumps[*i].note.is_none() && is_profile(&sheet.jumps[*i].name);
        form.marks = (0..sheet.jumps.len()).filter(is_profile).collect();
        taken.extend(form.marks.iter().map(|i| At::Jump(*i)));
        // A sum is right without anybody else saying so.
        let is_sum = |said: &crate::Said| said.asked.ends_with(" =");
        let mut order = match sheet.said.as_ref().is_some_and(is_sum) {
            true => Vec::new(),
            false => sort.order().to_vec(),
        };
        // What is seen stands first where the engine has it first.
        if sort == Sort::Question && sheet.films_lead {
            order.sort_by_key(|kind| *kind != Kind::Watch);
        }
        for kind in order {
            if let Some(branch) = form.branch(sheet, kind, &taken) {
                taken.extend(&branch.items);
                form.branches.push(branch);
            }
        }
        // What it costs is said of the shops that stand there, and of no other.
        if sort == Sort::Ware
            && let Some(shops) = form.branches.iter().find(|b| b.kind == Kind::Where)
        {
            form.line.extend(costs(sheet, &shops.items));
        }
        form
    }

    fn look(&mut self, sheet: &Sheet, taken: &mut Vec<At>) {
        let clip = |ok: &dyn Fn(&Clip) -> bool| {
            sheet
                .clips
                .iter()
                .position(|c| c.picture.is_some() && ok(c))
        };
        let shot = sheet.shots.iter().position(|shot| !shot.is_small());
        // What is wide fills the place over a name, and a still of a film says
        // more than its poster.
        let is_wide = |shot: &crate::Shot| {
            let size = shot.picture.width.zip(shot.picture.height);
            size.is_some_and(|(w, h)| w > 420 && w * 5 > h * 6) && !shot.is_small()
        };
        let wide = sheet.shots.iter().take(8).position(is_wide);
        self.large = match self.sort {
            Sort::Film | Sort::Game => {
                // A trailer whose still is only there as small as a stamp
                // starts from the button alone.
                let sharp = clip(&|c| is_trailer(c) && c.sharper().is_some());
                let any = clip(&is_trailer);
                match (sharp, wide.or(shot), any) {
                    (Some(i), ..) | (None, None, Some(i)) => Large::Clip(i),
                    (None, Some(i), _) => Large::Shot(i),
                    (None, None, None) => Large::None,
                }
            }
            Sort::Team if !sheet.tables.is_empty() || !sheet.meets.is_empty() => Large::None,
            Sort::App | Sort::Company if self.own.is_some() => Large::Own,
            Sort::Question | Sort::List | Sort::Answer | Sort::Word | Sort::Money => Large::None,
            sort => {
                let best = match sort {
                    Sort::Place => wide.or(shot),
                    _ => shot,
                };
                // What an engine shows of it is often only as large as a
                // stamp, and an encyclopedia has the same in full.
                let is_sharp = |i: &usize| {
                    let picture = &sheet.shots[*i].picture;
                    let size = picture.width.zip(picture.height);
                    size.is_some_and(|(w, h)| w.max(h) >= SHARP)
                };
                match best.or((!sheet.shots.is_empty()).then_some(0)) {
                    Some(i) if is_sharp(&i) => Large::Shot(i),
                    _ => Large::Own,
                }
            }
        };
        if self.large == Large::Own {
            let name = joined(&sheet.name);
            let has = |i: &usize| sheet.pages[*i].door.is_some();
            let book = |page: &Page| page.door.is_some() && is_book(&page.site);
            let says = |page: &Page| {
                page.door.is_some() && !is_posts(&page.site) && joined(&page.title).contains(&name)
            };
            let all = &sheet.pages;
            self.shared = self
                .own
                .filter(has)
                .or_else(|| all.iter().position(book))
                .or_else(|| all.iter().position(says));
            self.instead = match self.sort {
                Sort::Place => wide.or(shot),
                _ => shot.or(wide),
            };
            taken.extend(self.instead.map(At::Shot));
        }
        match self.large {
            Large::Shot(i) => taken.push(At::Shot(i)),
            Large::Clip(i) => taken.push(At::Clip(i)),
            _ => {}
        }
    }

    fn tell(&mut self, sheet: &Sheet) {
        let about = sheet.about.clone().filter(|about| !about.is_empty());
        self.line.extend(about);
        let fact = |names: &[&str]| {
            let mut all = sheet.facts.iter();
            all.find(|(name, _)| names.iter().any(|n| joined(name) == *n))
        };
        let made = fact(&["director", "programcreator", "directors", "creators"]);
        if let Some((_, by)) = made.filter(|_| self.sort == Sort::Film) {
            self.line
                .push(by.split(", ").take(2).collect::<Vec<_>>().join(", "));
        }
        // Whether one of its shops is open says nothing of the house itself.
        let counts = |i: &usize| self.sort != Sort::Company || sheet.figures[*i].of.is_some();
        self.figures = (0..sheet.figures.len()).filter(counts).collect();
        // A sentence says what somebody does not know yet. Of a film the line
        // of facts and the figures do.
        let own = self.own.and_then(|own| sheet.pages[own].text.as_ref());
        self.words = (sheet.words.as_ref().into_iter())
            .chain(own)
            // A house speaks to a country in its own language. Then what an
            // encyclopedia says of it is read, or the line over it is enough.
            .chain(
                sheet
                    .pages
                    .iter()
                    .filter(|p| p.is_known_there())
                    .filter_map(|p| p.text.as_ref()),
            )
            .find(|words| !crate::tongue::is_foreign(words, &sheet.language))
            .or_else(|| {
                sheet
                    .words
                    .as_ref()
                    .or(own)
                    .filter(|_| sheet.about.is_none())
            })
            .filter(|_| self.sort.is_one())
            .cloned();
        let has_age = sheet.facts.iter().any(|(_, value)| value.contains("(age"));
        let is_told = |name: &str| match self.sort {
            Sort::Person if has_age && name == "Age" => true,
            // They stand in their own branch, or in the line.
            Sort::Film => true,
            _ => says(name, &["with", "director"]),
        };
        let facts = sheet.facts.iter().filter(|(name, _)| !is_told(name));
        self.facts = facts.take(4).cloned().collect();
    }

    fn act(&mut self, sheet: &Sheet, on: Computer, taken: &mut Vec<At>) {
        let mut act = |does, at, words: String| {
            if self.acts.len() < 2 && self.acts.iter().all(|act| act.at != at) {
                self.acts.push(Act { does, at, words });
                taken.push(at);
            }
        };
        let trailer = match self.large {
            Large::Clip(i) => Some(i),
            _ if matches!(self.sort, Sort::Film | Sort::Game) => {
                sheet.clips.iter().position(is_trailer)
            }
            _ => None,
        };
        if let Some(i) = trailer {
            let words = match is_trailer(&sheet.clips[i]) {
                true => "Play the trailer",
                false => "Play",
            };
            act(Does::Play, At::Clip(i), words.to_owned());
        }
        if let Some(own) = self.own {
            let page = &sheet.pages[own];
            let at = page.at.as_ref().or(sheet.home.as_ref());
            let host = at.and_then(Url::host_str).unwrap_or(&page.site);
            let host = host.strip_prefix("www.").unwrap_or(host);
            act(Does::Open, At::Page(own), format!("Open {host}"));
        }
        if matches!(self.sort, Sort::App | Sort::Game)
            && let Some((i, words)) = download(sheet, on)
        {
            act(Does::Get, At::Jump(i), words);
        }
        if self.sort == Sort::Game {
            let shop = sheet.pages.iter().position(|page| self::on(page, &PLAYS));
            if let Some(i) = shop {
                let words = format!("Open on {}", sheet.pages[i].site);
                act(Does::Buy, At::Page(i), words);
            }
        }
        if matches!(self.sort, Sort::Place | Sort::List) {
            let way = |jump: &Jump| {
                let at = jump.at.as_ref().and_then(Url::host_str);
                at.is_some_and(|at| at.starts_with("maps."))
            };
            let map = sheet
                .pages
                .iter()
                .position(|page| host(page).starts_with("maps."));
            match (sheet.jumps.iter().position(way), map) {
                (Some(i), _) => act(Does::Go, At::Jump(i), sheet.jumps[i].name.clone()),
                (None, Some(i)) => act(Does::Go, At::Page(i), "Open the map".to_owned()),
                _ => {}
            }
        }
    }

    /// What somebody who looks a town up wants to know of it next.
    fn turn(&mut self, sheet: &Sheet) {
        let first = sheet.words.as_deref().unwrap_or_default();
        let first = first.split(". ").next().unwrap_or_default();
        let about = sheet.about.as_deref().unwrap_or(first);
        let about = if about.is_empty() { first } else { about };
        let name = &sheet.name;
        if self.sort == Sort::Company {
            self.turns = vec![("Share price", format!("{name} share price"))];
            if !sheet.pages.iter().any(|page| page.is_story) && sheet.about_it.is_empty() {
                self.turns.push(("News", format!("{name} news")));
            }
            let has_help = |jump: &Jump| says(&jump.name, &["support", "help", "contact"]);
            if !sheet.jumps.iter().any(has_help) {
                self.turns.push(("Support", format!("{name} support")));
            }
        }
        if self.sort == Sort::Place && says(about, &TOWNS) && sheet.hours.is_none() {
            self.turns = vec![
                ("Weather", format!("weather {name}")),
                ("Local time", format!("time in {name}")),
                ("Things to do", format!("things to do in {name}")),
                ("Restaurants", format!("restaurants in {name}")),
                ("Hotels", format!("hotels in {name}")),
            ];
        }
    }

    fn branch(&self, sheet: &Sheet, kind: Kind, taken: &[At]) -> Option<Branch> {
        let is_free = |at: &At| !taken.contains(at);
        let pages = |ok: &dyn Fn(&Page) -> bool| -> Vec<At> {
            let all = sheet.pages.iter().enumerate();
            let all = all.filter(|(_, page)| ok(page)).map(|(i, _)| At::Page(i));
            all.filter(is_free).collect()
        };
        let voices = || (0..sheet.voices.len()).map(At::Voice);
        let events = || (0..sheet.about_it.len()).map(At::Event);
        let mut quote = None;
        let mut grows = None;
        let mut name = String::new();
        let mut items: Vec<At> = match kind {
            Kind::Choice => {
                match sheet.days.is_some() {
                    true => "Flights",
                    false => "Places",
                }
                .clone_into(&mut name);
                pages(&is_choice)
            }
            Kind::Parts => {
                let own = |jump: &Jump| jump.at.is_none() && jump.note.is_none();
                name = match self.own.map(|own| &sheet.pages[own]) {
                    Some(page) if !host(page).is_empty() => format!("On {}", host(page)),
                    _ => "Go to".to_owned(),
                };
                let all = sheet.jumps.iter().enumerate().filter(|(_, jump)| own(jump));
                all.map(|(i, _)| At::Jump(i)).filter(is_free).collect()
            }
            Kind::Watch => {
                "Videos".clone_into(&mut name);
                grows = Some(Grow::Videos);
                let all = sheet.clips.iter().enumerate();
                let seen = all.filter(|(_, clip)| clip.picture.is_some());
                seen.map(|(i, _)| At::Clip(i)).filter(is_free).collect()
            }
            Kind::Where => self.places(sheet, taken, &mut name),
            Kind::Pictures => {
                "Images".clone_into(&mut name);
                grows = Some(Grow::Images);
                (0..sheet.shots.len())
                    .map(At::Shot)
                    .filter(is_free)
                    .collect()
            }
            Kind::Say => {
                "What people say".clone_into(&mut name);
                let mut said: Vec<At> = voices().filter(is_free).collect();
                // What people ask each other is asked here by its site.
                if self.sort == Sort::Question {
                    said.extend(pages(&|page| is_posts(&page.site)));
                }
                let text = |at: &At| match at {
                    At::Voice(i) => sheet.voices[*i].text.as_deref(),
                    At::Page(i) => sheet.pages[*i].text.as_deref(),
                    _ => None,
                };
                let word = |at: &At| Some((*at, sentence(text(at)?)?));
                quote = said.iter().find_map(word);
                let own = |at: &At| quote.as_ref().is_none_or(|(of, _)| of != at);
                let rest = pages(&|page| !page.is_story && self.sort.is_one());
                let rest = rest.into_iter().chain(said.iter().copied().filter(own));
                let first = quote.iter().map(|(at, _)| *at);
                if said.is_empty() {
                    return None;
                }
                first.chain(rest).collect()
            }
            Kind::Read => {
                match self.sort {
                    Sort::Ware => "Reviews and shops",
                    _ => "Pages",
                }
                .clone_into(&mut name);
                grows = Some(Grow::Pages);
                let name = crate::words::tokens(&sheet.name);
                let is_of_it = |page: &Page| match self.sort {
                    // A shop has things of the same name as well.
                    Sort::App | Sort::Company => {
                        let said = crate::words::tokens(&page.title);
                        page.price.is_none() && name.iter().all(|word| said.contains(word))
                    }
                    // What people say stands on its own.
                    Sort::Question => !is_posts(&page.site),
                    _ => true,
                };
                pages(&|page| !page.is_story && is_of_it(page))
            }
            Kind::Turns => {
                name = match self.sort {
                    Sort::Place => format!("In {}", sheet.name),
                    _ => format!("More on {}", sheet.name),
                };
                (0..self.turns.len()).map(At::Turn).collect()
            }
            Kind::Cast => {
                "Cast".clone_into(&mut name);
                (0..sheet.people.len()).map(At::Person).collect()
            }
            Kind::News => {
                "News".clone_into(&mut name);
                grows = Some(Grow::News);
                let stories = pages(&|page| page.is_story).into_iter();
                stories.chain(events().filter(is_free)).collect()
            }
            Kind::Wares => {
                match self.sort {
                    Sort::Company | Sort::App => "Products",
                    Sort::Ware => "Similar",
                    Sort::Question => "To buy",
                    _ => "Shops",
                }
                .clone_into(&mut name);
                // What is not shown of them is what there is more of.
                grows = (sheet.wares.len() > MOST).then_some(Grow::Shops);
                // The thing itself is not one like it.
                let is_like = |i: &usize| {
                    let ware = &sheet.wares[*i];
                    self.sort != Sort::Ware || !is_same(&sheet.name, &ware.title)
                };
                let all = (0..sheet.wares.len()).filter(is_like).map(At::Ware);
                all.filter(is_free).collect()
            }
            Kind::Near => {
                "Near you".clone_into(&mut name);
                grows = (sheet.nearby.len() > MOST).then_some(Grow::Places);
                (0..sheet.nearby.len()).map(At::Near).collect()
            }
            Kind::Table => {
                "Standings".clone_into(&mut name);
                (0..sheet.tables.len()).map(At::Table).collect()
            }
            Kind::Meets => {
                "Matches".clone_into(&mut name);
                // The one that matters now stands with the name.
                (1..sheet.meets.len()).map(At::Meet).collect()
            }
            Kind::Asks => {
                "Questions people ask".clone_into(&mut name);
                (0..sheet.asks.len()).map(At::Ask).collect()
            }
        };
        items.truncate(match kind {
            // Nobody looks up where a sum is from in more places than these.
            Kind::Read | Kind::Asks if self.sort == Sort::Answer => 3,
            // The rest of them is one press away.
            Kind::Pictures | Kind::Say | Kind::Read => 2 * MOST,
            _ => MOST,
        });
        (!items.is_empty()).then_some(Branch {
            kind,
            name,
            items,
            grows,
            quote,
        })
    }

    /// Where it is seen, heard, played or bought, each with what it costs.
    fn places(&self, sheet: &Sheet, taken: &[At], name: &mut String) -> Vec<At> {
        let jumps = sheet.jumps.iter().enumerate();
        let jumps = jumps.filter(|(_, jump)| jump.note.is_some());
        let mut all: Vec<At> = jumps.map(|(i, _)| At::Jump(i)).collect();
        let sites: &[&str] = match self.sort {
            Sort::Film => &[],
            Sort::Music => &HEARD,
            Sort::Game => &PLAYS,
            _ => &[],
        };
        let is_sold = |page: &Page| {
            matches!(self.sort, Sort::Ware | Sort::Book | Sort::Game) && page.price.is_some()
        };
        let pages = sheet.pages.iter().enumerate();
        let pages = pages.filter(|(_, page)| on(page, sites) || is_sold(page));
        all.extend((0..sheet.offers.len()).map(At::Offer));
        all.extend(pages.map(|(i, _)| At::Page(i)));
        if self.sort == Sort::Ware {
            all.extend(sold(sheet, &all));
        }
        all.retain(|at| !taken.contains(at));
        match self.sort {
            Sort::Film => "Where to watch",
            Sort::Music => "Listen",
            Sort::Game => "Where to play",
            _ => "Where to buy",
        }
        .clone_into(name);
        all
    }
}

/// Whether something is sold under the name of the thing itself. A larger or
/// a smaller one of the kind is another.
pub fn is_same(name: &str, title: &str) -> bool {
    const OTHER: [&str; 10] = [
        "max", "plus", "mini", "ultra", "lite", "se", "fe", "pro", "air", "case",
    ];
    let (name, title) = (crate::words::tokens(name), crate::words::tokens(title));
    let is_other = |word: &String| OTHER.contains(&word.as_str()) && !name.contains(word);
    !name.is_empty() && name.iter().all(|word| title.contains(word)) && !title.iter().any(is_other)
}

/// The thing itself among what is sold, once of every shop that is not there
/// yet.
fn sold(sheet: &Sheet, there: &[At]) -> Vec<At> {
    let shop = |at: &At| match at {
        At::Page(i) => Some(joined(&sheet.pages[*i].site)),
        At::Offer(i) => Some(joined(&sheet.offers[*i].shop)),
        _ => None,
    };
    let mut shops: Vec<String> = there.iter().filter_map(shop).collect();
    let mut out = Vec::new();
    for (i, ware) in sheet.wares.iter().enumerate() {
        let shop = joined(&ware.site);
        let is_new = !shop.is_empty() && !shops.contains(&shop);
        if is_new && ware.price.is_some() && is_same(&sheet.name, &ware.title) {
            shops.push(shop);
            out.push(At::Ware(i));
        }
    }
    out
}

/// The least it is sold for by those shops, and by how many.
fn costs(sheet: &Sheet, shops: &[At]) -> Option<String> {
    let price = |at: &At| match at {
        At::Page(i) => sheet.pages[*i].price.as_deref(),
        At::Offer(i) => Some(sheet.offers[*i].price.as_str()),
        At::Ware(i) => sheet.wares[*i].price.as_deref(),
        _ => None,
    };
    let all: Vec<_> = shops.iter().filter_map(price).collect();
    let all: Vec<_> = all.into_iter().filter_map(crate::sheet::cost).collect();
    let kind = all.first()?.1;
    let mut all: Vec<_> = all.into_iter().filter(|(_, own, _)| *own == kind).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One that is far below the others is for a part of it.
    let middle = all[all.len() / 2].0;
    let least = all.iter().find(|(much, ..)| *much > middle * 0.4)?;
    Some(match all.len() {
        1 => least.2.clone(),
        n => format!("From {} in {n} shops", least.2),
    })
}

/// Where a site of this name is at home, if only one has it.
pub fn site_named(name: &str) -> Option<Url> {
    crate::catalog::home(name)
}

/// Where people write, by the name of the place: "Reddit" is reddit.com.
pub fn posts_at(name: &str) -> Option<&'static str> {
    Some(match name {
        "X" => "x.com",
        "Reddit" => "reddit.com",
        "YouTube" => "youtube.com",
        "Vimeo" => "vimeo.com",
        "Instagram" => "instagram.com",
        "Facebook" => "facebook.com",
        "LinkedIn" => "linkedin.com",
        "TikTok" => "tiktok.com",
        "Discord" => "discord.com",
        "GitHub" => "github.com",
        "Telegram" => "telegram.org",
        "Twitch" => "twitch.tv",
        "Bluesky" => "bsky.app",
        "Mastodon" => "mastodon.social",
        "Threads" => "threads.net",
        "Pinterest" => "pinterest.com",
        "Stack Overflow" => "stackoverflow.com",
        _ => return None,
    })
}

/// Where somebody speaks for themselves, rather than a part of their place.
fn is_profile(name: &str) -> bool {
    is_posts(name)
        || matches!(
            name,
            "Reddit" | "Discord" | "GitHub" | "Telegram" | "Twitch" | "Bluesky" | "Mastodon"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_somebody_wrote_is_told_word_for_word_or_not_at_all() {
        let whole = "I think its value to a casual user is portability. And more";
        assert_eq!(
            sentence(whole).as_deref(),
            Some("I think its value to a casual user is portability.")
        );
        for cut in [
            "It is the best tool I ever …",
            "short.",
            "and so it goes on and on for a while, as it does.",
            "Install it · Run it · Be happy with whatever comes of that.",
        ] {
            assert_eq!(sentence(cut), None, "{cut}");
        }
    }

    #[test]
    fn what_a_thing_costs_is_said_of_the_shops_that_stand_there() {
        let page = |site: &str, title: &str, price: &str| Page {
            id: format!("{site} {title}"),
            url: Url::parse("https://shop.example/lamp").unwrap(),
            at: None,
            door: None,
            title: title.into(),
            site: site.into(),
            by: None,
            icon: None,
            text: None,
            when: None,
            price: Some(price.into()),
            rating: None,
            offers: None,
            picture: None,
            good: Default::default(),
            hours: None,
            passing: None,
            open: None,
            ask: None,
            is_story: false,
        };
        let sheet = Sheet {
            name: "Lamp 3 Pro".into(),
            pages: vec![
                page("North", "Lamp 3 Pro", "$90"),
                page("South", "Lamp 3 Pro", "$80"),
                page("West", "Lamp 3 Pro", "$95"),
            ],
            wares: vec![
                page("East", "Lamp 3 Pro, black", "$70"),
                page("East", "Lamp 3 Pro, white", "$60"),
                page("North", "Lamp 3 Pro", "$20"),
                page("East", "Lamp 3 Pro Max", "$140"),
                page("East", "Lamp 2", "$40"),
            ],
            ..Sheet::default()
        };
        let form = Form::of(&sheet, Computer::Mac);
        assert_eq!(form.sort, Sort::Ware);
        let of = |kind| {
            let mut all = form.branches.iter().filter(move |b| b.kind == kind);
            all.next().map(|b| b.items.clone()).unwrap_or_default()
        };
        assert_eq!(of(Kind::Where).last(), Some(&At::Ware(0)));
        assert_eq!(of(Kind::Wares), [At::Ware(3), At::Ware(4)]);
        assert_eq!(form.line, ["From $70 in 4 shops"]);
    }

    #[test]
    fn an_app_is_had_where_its_own_page_says_so() {
        let url = |path: &str| Url::parse(&format!("https://app.example/{path}")).unwrap();
        let told = |gets| crate::Told {
            gets,
            ..Default::default()
        };
        let had = |told: crate::Told| {
            let mut sheet = Sheet::default();
            let lacks = sheet.lacks_gets(&told, Computer::Mac);
            sheet.take_gets(&told, Computer::Mac);
            assert!(!sheet.lacks_gets(&told, Computer::Mac));
            let get = download(&sheet, Computer::Mac);
            assert_eq!(lacks, get.is_some());
            get.map(|(i, words)| (words, sheet.jumps[i].url.path().to_owned()))
        };
        let (mac, windows) = (Some(Computer::Mac), Some(Computer::Windows));
        let both = vec![(windows, url("win")), (mac, url("mac"))];
        let is = |words: &str, path: &str| Some((words.to_owned(), path.to_owned()));
        assert_eq!(had(told(both)), is("Download for Mac", "/mac"));
        let all = vec![(windows, url("download")), (None, url("download"))];
        assert_eq!(had(told(all)), is("Download", "/download"));
        assert_eq!(had(told(vec![(windows, url("win"))])), None);
    }
}
