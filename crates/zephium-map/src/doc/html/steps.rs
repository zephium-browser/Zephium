//! How something is done, as a page tells it: what to have ready and its
//! steps, in the page's own words and order. The page may say so in its linked
//! data, count its headings or write an ordered list. One that does none of it
//! clearly gives nothing.

use super::*;
use serde_json::Value;

const MAX_STEPS: usize = 64;
const MAX_WAYS: usize = 12;
const MAX_NEEDS: usize = 80;
const MAX_WORDS: usize = 2400;
/// Fewer are no way to do a thing, only a list.
const LEAST: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HowTo {
    pub title: String,
    /// One, or several where the page tells of more: parts, places, variants.
    pub ways: Vec<Way>,
    /// The film of it on this page, where it can be seen by itself.
    pub film: Option<Url>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Way {
    pub name: String,
    /// What to have ready before it begins.
    pub needs: Vec<String>,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub title: String,
    pub words: String,
    pub picture: Option<Url>,
}

/// A page one level further down that a page without steps leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct Further {
    pub name: String,
    pub url: Url,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    Steps(HowTo),
    /// It only names what can be done, each on a page of its own.
    Further(Vec<Further>),
}

pub fn told(page: &Url, html: &[u8]) -> Option<Told> {
    if html.len() > DocLimits::STEPS.input_bytes as usize {
        return None;
    }
    let arena = decode::parse(html, None, DocLimits::STEPS);
    let root = arena.node(0);
    let mut tabs = vec![];
    read_tabs(root, &mut tabs);
    let mut walk = Walk {
        page,
        tabs,
        pieces: vec![],
        shared: vec![],
        depth: 0,
        low: 0,
        words: String::new(),
        linked: 0,
        further: vec![],
    };
    walk.go(root, Under::default());
    walk.flush();
    let Walk {
        pieces,
        shared,
        further,
        ..
    } = walk;
    let mut records = vec![];
    linked(root, &mut records, 0);
    let mut how = HowTo::default();
    for record in &records {
        read_record(record, page, &mut how, 0);
    }
    let counted = counted(&pieces, &shared);
    let listed = listed(&pieces);
    if how.ways.iter().map(|w| w.steps.len()).sum::<usize>() < 2 {
        how.ways = if counted.is_empty() { listed } else { counted };
    } else {
        // The records name the steps; their pictures may only be on the page.
        for way in &mut how.ways {
            if way.steps.iter().any(|s| s.picture.is_some()) {
                continue;
            }
            let same = |w: &&Way| w.steps.len() == way.steps.len();
            if let Some(seen) = counted.iter().chain(&listed).find(same) {
                for (step, seen) in way.steps.iter_mut().zip(&seen.steps) {
                    step.picture.clone_from(&seen.picture);
                }
            }
        }
    }
    how.ways.truncate(MAX_WAYS);
    if let [one] = &mut how.ways[..] {
        one.name.clear();
    }
    if how.ways.is_empty() {
        return (further.len() >= LEAST).then_some(Told::Further(further));
    }
    if how.title.is_empty() {
        how.title = title(root, &pieces);
    }
    if how.film.is_none() {
        how.film = pieces.iter().find_map(|p| match p {
            Piece::Film(url) => Some(url.clone()),
            _ => None,
        });
    }
    Some(Told::Steps(how))
}

/// The heading that the page's own title repeats, or its first large one.
fn title(root: NodeRef, pieces: &[Piece]) -> String {
    fn find<'a>(n: NodeRef<'a>, depth: usize) -> Option<NodeRef<'a>> {
        match n.tag() {
            "title" => Some(n),
            "body" => None,
            _ if depth > 4 => None,
            _ => n.children().find_map(|child| find(child, depth + 1)),
        }
    }
    let mut whole = String::new();
    if let Some(n) = find(root, 0) {
        letters(n, &mut whole);
    }
    let whole = tidy(&whole);
    let heads = pieces.iter().filter_map(|p| match p {
        Piece::Head(level, words) => Some((*level, words)),
        _ => None,
    });
    let named = heads.clone().find(|(_, words)| {
        words.split(' ').count() > 1 && whole.to_lowercase().contains(&words.to_lowercase())
    });
    let first = || heads.clone().find(|(level, _)| *level == 1);
    let site = [" | ", " - ", " – ", " — "];
    let short = site.iter().find_map(|cut| whole.split_once(cut));
    match named.or_else(first) {
        Some((_, words)) => words.clone(),
        None => short.map_or(whole.clone(), |(name, _)| name.to_owned()),
    }
}

/// The part of a page that steps can be found in, in its order.
#[derive(Debug, PartialEq)]
enum Piece {
    Head(u8, String),
    /// A block of words, and how many letters of it lead elsewhere.
    Words(String, usize),
    Picture(Url),
    Film(Url),
    Open(Kind),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    List {
        ordered: bool,
    },
    Item,
    /// One of several that take turns in the same place, by its name.
    Panel(String),
}

#[derive(Clone, Copy, Default)]
struct Under {
    link: bool,
    head: bool,
    /// Right below the body.
    top: bool,
}

struct Walk<'a> {
    page: &'a Url,
    /// What the tabs of the page are called, by their ids.
    tabs: Vec<(&'a str, String)>,
    pieces: Vec<Piece>,
    /// How deep the innermost place is that holds a piece and the one before.
    shared: Vec<usize>,
    depth: usize,
    /// The least depth since the last piece.
    low: usize,
    words: String,
    linked: usize,
    further: Vec<Further>,
}

fn is_inline(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "abbr"
            | "b"
            | "bdi"
            | "code"
            | "em"
            | "font"
            | "i"
            | "kbd"
            | "mark"
            | "q"
            | "s"
            | "small"
            | "span"
            | "strong"
            | "sub"
            | "sup"
            | "time"
            | "u"
            | "wbr"
    )
}

fn is_aside(n: &NodeRef) -> bool {
    matches!(
        n.tag(),
        "nav" | "footer" | "aside" | "form" | "dialog" | "select" | "textarea"
    ) || n.attr("role").is_some_and(|role| {
        matches!(
            role,
            "navigation" | "contentinfo" | "complementary" | "search" | "dialog" | "tooltip"
        )
    })
}

/// Words only for those who listen, and signs that open what is beside them.
fn is_unsaid(n: &NodeRef) -> bool {
    let classes = n.attr("class").unwrap_or_default().split_ascii_whitespace();
    classes.into_iter().any(|class| {
        class.ends_with("visually-hidden")
            || class.ends_with("sr-only")
            || is_inline(n.tag()) && class.contains("toggle-")
    })
}

/// Words as they are read: one space between two, and nothing unseen.
fn tidy(words: &str) -> String {
    let words = crate::flatten(&crate::clean_text(words));
    match words.len() > MAX_WORDS {
        true => words[..words.floor_char_boundary(MAX_WORDS)].to_owned(),
        false => words,
    }
}

fn read_tabs<'a>(n: NodeRef<'a>, tabs: &mut Vec<(&'a str, String)>) {
    if n.attr("role") == Some("tab") {
        if let Some(id) = n.attr("id") {
            let mut words = String::new();
            letters(n, &mut words);
            tabs.push((id, tidy(&words)));
        }
        return;
    }
    n.children().for_each(|child| read_tabs(child, tabs));
}

fn letters(n: NodeRef, words: &mut String) {
    if n.is_text() {
        words.push_str(n.text());
    } else if !omitted_tag(n.tag()) {
        if !is_inline(n.tag()) {
            words.push(' ');
        }
        n.children().for_each(|child| letters(child, words));
    }
}

/// The part of a link's words that its address repeats: "The classic HALF
/// WINDSOR" to "/half-windsor" is "Half windsor".
fn called(words: &str, address: &str) -> Option<String> {
    let bare = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let wanted = bare(address);
    let all: Vec<&str> = words.split(' ').collect();
    let name = (0..all.len()).find_map(|from| {
        let to = (from..all.len()).find(|to| bare(&all[from..=*to].concat()) == wanted)?;
        Some(all[from..=to].join(" "))
    })?;
    if wanted.is_empty() || name.chars().any(char::is_lowercase) {
        return (!wanted.is_empty()).then_some(name);
    }
    let mut letters = name.chars();
    let first = letters.next()?;
    Some(first.to_string() + &letters.as_str().to_lowercase())
}

/// The film itself, where a page holds the player of a site for films.
fn film_of(url: &Url) -> Option<Url> {
    let host = url.host_str()?.trim_start_matches("www.");
    if !matches!(host, "youtube.com" | "youtube-nocookie.com" | "youtu.be") {
        return None;
    }
    let mut path = url.path_segments()?;
    let id = match (host, path.next()?) {
        ("youtu.be", id) => id.to_owned(),
        (_, "embed" | "shorts") => path.next()?.to_owned(),
        (_, "watch") => url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
        _ => return None,
    };
    let is_id = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    if id.len() != 11 || !id.chars().all(is_id) {
        return None;
    }
    Url::parse(&format!("https://www.youtube.com/watch?v={id}")).ok()
}

impl Walk<'_> {
    fn tab(&self, id: &str) -> Option<String> {
        let tab = self.tabs.iter().find(|(tab, _)| *tab == id)?;
        Some(tab.1.clone()).filter(|name| !name.is_empty())
    }

    /// A link to a page right below this one.
    fn further(&mut self, n: &NodeRef, first: usize) {
        let words = tidy(self.words.get(first..).unwrap_or_default());
        let to = n.attr("href").filter(|_| !n.clipped("href"));
        let Some(mut url) = to.and_then(|href| self.page.join(href.trim()).ok()) else {
            return;
        };
        url.set_fragment(None);
        url.set_query(None);
        let here = self.page.path().trim_end_matches('/');
        let below = url.path().strip_prefix(here).map(|p| p.trim_matches('/'));
        let is_below = below.is_some_and(|p| !p.is_empty() && !p.contains('/'));
        let is_here = here.len() > 1 && url.origin() == self.page.origin();
        if !is_here || !is_below || self.further.len() >= MAX_STEPS {
            return;
        }
        let Some(name) = called(&words, below.unwrap_or_default()) else {
            return;
        };
        if self.further.iter().all(|f| f.url != url && f.name != name) {
            self.further.push(Further { name, url });
        }
    }

    fn push(&mut self, piece: Piece) {
        self.pieces.push(piece);
        self.shared.push(self.low.min(self.depth));
        self.low = self.depth;
    }

    /// What can be pressed beside the words says nothing of what is done.
    fn flush(&mut self) {
        let words = tidy(&std::mem::take(&mut self.words));
        let linked = std::mem::take(&mut self.linked);
        let is_sign = linked + 2 >= words.len() && words.split(' ').count() <= 3;
        if !words.is_empty() && !is_sign {
            self.push(Piece::Words(words, linked));
        }
    }

    /// Goes into a block, whose words are its own.
    fn block(&mut self, n: NodeRef, under: Under) {
        self.flush();
        self.depth += 1;
        self.go(n, under);
        self.flush();
        self.depth -= 1;
        self.low = self.low.min(self.depth);
    }

    fn picture(&mut self, n: &NodeRef) {
        // A sign beside a line is no picture of what is done.
        let small = |key| {
            let side = n.attr(key).and_then(|v| v.trim().parse::<u32>().ok());
            side.is_some_and(|side| side < 96)
        };
        if small("width") || small("height") {
            return;
        }
        let set = n.attr("srcset").filter(|_| !n.clipped("srcset"));
        let set = set.and_then(|set| picture::nearest(set, 960));
        let of = |key| n.attr(key).filter(|_| !n.clipped(key));
        let source = set.or(of("data-src")).or(of("src"));
        let url = source.and_then(|s| self.page.join(s.trim()).ok());
        if let Some(url) = url.filter(|url| url.scheme() == "https") {
            self.push(Piece::Picture(url));
        }
    }

    fn go(&mut self, n: NodeRef, under: Under) {
        for child in n.children() {
            self.one(child, under);
        }
    }

    fn one(&mut self, n: NodeRef, mut under: Under) {
        if n.is_text() {
            self.words.push_str(n.text());
            if under.link {
                self.linked += n.text().trim().len();
            }
            return;
        }
        let tag = n.tag();
        // An open dialog hides what is under it from those who listen, and the
        // classes of the whole say what the browser can do.
        let holds_all = matches!(tag, "html" | "body" | "main");
        let is_left_out = match holds_all || under.top {
            true => n.has_attr("hidden") || !holds_all && chrome(&n),
            false => hidden(&n) || chrome(&n) || excluded(marks(&n)),
        };
        if omitted_tag(tag) || is_left_out || is_aside(&n) || is_unsaid(&n) {
            return;
        }
        under.top = tag == "body";
        match tag {
            "br" => self.words.push(' '),
            "img" => {
                // It stands beside the words it is in, not between them.
                self.picture(&n);
            }
            "iframe" => {
                let film = n.attr("src").and_then(|s| self.page.join(s).ok());
                if let Some(film) = film.and_then(|u| film_of(&u)) {
                    self.push(Piece::Film(film));
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !under.head => {
                self.flush();
                under.head = true;
                self.go(n, under);
                let words = tidy(&std::mem::take(&mut self.words));
                self.linked = 0;
                if !words.is_empty() {
                    self.push(Piece::Head(tag.as_bytes()[1] - b'0', words));
                }
            }
            "button" if !under.head => {}
            "ol" | "ul" => {
                self.flush();
                let ordered = tag == "ol";
                self.within(Kind::List { ordered }, n, under);
            }
            "li" => self.within(Kind::Item, n, under),
            _ if is_inline(tag) => {
                let first = self.words.len();
                under.link |= tag == "a";
                self.go(n, under);
                if tag == "a" {
                    self.further(&n, first);
                }
            }
            _ => {
                let panel = n.attr("aria-labelledby").filter(|_| {
                    // A tab says which place it is for, or is named by it.
                    n.attr("role").is_none_or(|role| role == "tabpanel")
                });
                let name = panel.and_then(|id| self.tab(id));
                match name {
                    Some(name) => self.within(Kind::Panel(name), n, under),
                    None if under.head => {
                        self.words.push(' ');
                        self.go(n, under);
                    }
                    None => self.block(n, under),
                }
            }
        }
    }

    fn within(&mut self, kind: Kind, n: NodeRef, under: Under) {
        self.flush();
        self.push(Piece::Open(kind));
        self.block(n, under);
        self.push(Piece::Close);
    }
}

/// "Step 3: Lift the screen" counts to 3, with "step" before it.
fn number(words: &str) -> Option<(String, usize, &str)> {
    let from = words.find(|c: char| c.is_ascii_digit())?;
    let before = words[..from].trim();
    let digits = words[from..].bytes().take_while(u8::is_ascii_digit).count();
    let (count, rest) = words[from..].split_at(digits);
    let is_word = before.chars().all(char::is_alphabetic) && before.len() <= 16;
    let ends = rest.chars().next();
    // "3 eggs" and "2.5 cm" count nothing.
    let is_count = match ends {
        None => true,
        Some('.' | ')' | ':') => rest[1..].chars().next().is_none_or(char::is_whitespace),
        Some(c) => !before.is_empty() && (c.is_whitespace() || "-–—/".contains(c)),
    };
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || ".):-–—".contains(c));
    let count = count.parse().ok().filter(|n| *n <= MAX_STEPS)?;
    (is_word && is_count).then(|| (before.to_lowercase(), count, rest))
}

/// The words and the first picture of `pieces`.
fn step(title: &str, pieces: &[Piece]) -> Step {
    let mut words: Vec<&str> = vec![];
    let mut picture = None;
    for piece in pieces {
        match piece {
            Piece::Words(said, _) => words.push(said),
            Piece::Picture(url) if picture.is_none() => picture = Some(url.clone()),
            _ => {}
        }
    }
    let mut words = tidy_lines(&words);
    // Its name again, as the first thing it says.
    let name = title.trim_end_matches(['.', '!', ':']);
    let is_end = |c: char| ".!:\n".contains(c);
    if let Some(rest) = words.strip_prefix(name).filter(|_| !name.is_empty())
        && (rest.is_empty() || rest.starts_with(is_end))
    {
        words = rest.trim_start_matches(is_end).trim_start().to_owned();
    }
    Step {
        title: title.to_owned(),
        words,
        picture,
    }
}

fn tidy_lines(lines: &[&str]) -> String {
    let words = lines.join("\n");
    match words.len() > MAX_WORDS {
        true => words[..words.floor_char_boundary(MAX_WORDS)].to_owned(),
        false => words,
    }
}

/// The panel and the last heading before `at` that is not `left_out`: they say
/// what a way is.
fn named(pieces: &[Piece], at: usize, left_out: fn(&str) -> bool) -> (String, String) {
    let mut depth = 0usize;
    let mut head = String::new();
    for piece in pieces[..at].iter().rev() {
        match piece {
            Piece::Close => depth += 1,
            Piece::Open(_) if depth > 0 => depth -= 1,
            Piece::Open(Kind::Panel(name)) => return (name.clone(), head),
            Piece::Head(_, words)
                if head.is_empty() && number(words).is_none() && !left_out(words) =>
            {
                head.clone_from(words);
            }
            _ => {}
        }
    }
    (String::new(), head)
}

/// Where what `at` opens is closed.
fn closed(pieces: &[Piece], at: usize) -> usize {
    let mut depth = 0usize;
    for (i, piece) in pieces.iter().enumerate().skip(at) {
        match piece {
            Piece::Open(_) => depth += 1,
            Piece::Close => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i;
        }
    }
    pieces.len()
}

/// The steps under headings that count: "Step 1", "2.", "Krok 3".
fn counted(pieces: &[Piece], shared: &[usize]) -> Vec<Way> {
    let mut series: Vec<(u8, String, Vec<usize>)> = vec![];
    for (i, piece) in pieces.iter().enumerate() {
        let (level, words) = match piece {
            Piece::Head(level, words) => (*level, words),
            // A line that is nothing but "Step 1" is one too.
            Piece::Words(words, _) if words.len() <= 20 => (9, words),
            _ => continue,
        };
        let Some((before, n, rest)) = number(words) else {
            continue;
        };
        if level == 9 && (before.is_empty() || !rest.is_empty()) {
            continue;
        }
        let own = |s: &&mut (u8, String, Vec<usize>)| s.0 == level && s.1 == before;
        match series.iter_mut().rev().find(own) {
            Some(own) if n == own.2.len() + 1 => own.2.push(i),
            _ if n == 1 => series.push((level, before, vec![i])),
            _ => {}
        }
    }
    let lists: Vec<usize> = lists(pieces).into_iter().map(|(at, _)| at).collect();
    let mut ways: Vec<(usize, Way)> = vec![];
    for (_, before, at) in series.iter().filter(|s| s.2.len() >= LEAST) {
        // "1. Diamond push-ups" with steps of its own is one of several ways.
        let holds = |k: usize| {
            let to = at.get(k + 1).copied().unwrap_or(pieces.len());
            lists.iter().any(|list| (at[k]..to).contains(list))
        };
        let hold = (0..at.len()).filter(|k| holds(*k)).count();
        if before.is_empty() && hold * 3 >= at.len() * 2 {
            continue;
        }
        let parts = parts(pieces, shared, at);
        let title = |i: usize| match &pieces[i] {
            Piece::Head(_, words) | Piece::Words(words, _) => number(words),
            _ => None,
        };
        let steps = at.iter().zip(parts).map(|(&i, part)| {
            let before = step("", &pieces[part.start..i]);
            let after = step(title(i).map_or("", |t| t.2), &pieces[i + 1..part.end]);
            Step {
                picture: after.picture.or(before.picture),
                ..after
            }
        });
        let steps: Vec<_> = steps.collect();
        let said = |s: &Step| s.title.len() + s.words.len() >= 8;
        if steps.iter().filter(|s| said(s)).count() * 4 < steps.len() * 3 {
            continue;
        }
        ways.push((at[0], way(pieces, at[0], steps)));
    }
    chosen(ways)
}

/// What belongs to each of the headings `at`: the place it has for itself, with
/// what stands over it there, or else all up to the next heading.
fn parts(pieces: &[Piece], shared: &[usize], at: &[usize]) -> Vec<std::ops::Range<usize>> {
    let is_head = |p: &Piece| matches!(p, Piece::Head(..));
    let depth = |from: usize, to: usize| shared[from + 1..=to].iter().min().copied();
    let common = at.windows(2).filter_map(|two| depth(two[0], two[1])).min();
    let common = common.unwrap_or(0);
    let ends = |i: usize, low: usize| {
        let past = shared[i + 1..].iter().position(|d| *d < low);
        past.map_or(pieces.len(), |past| i + 1 + past)
    };
    let own = at.windows(2).all(|two| {
        let apart = shared[two[0] + 1..=two[1]].iter();
        apart.filter(|d| **d <= common).count() == 1
    });
    let ranges = at.iter().enumerate().map(|(k, &i)| {
        let first = match own {
            true => (0..=i).rev().find(|j| shared[*j] <= common).unwrap_or(i),
            false => i,
        };
        let last = ends(i, common + usize::from(own));
        let last = at.get(k + 1).map_or(last, |next| last.min(*next));
        let head = pieces[i + 1..last].iter().position(is_head);
        first..head.map_or(last, |head| i + 1 + head)
    });
    let mut ranges: Vec<_> = ranges.collect();
    // Each picture stands over its heading, and the last has none after it.
    let shows = |range: std::ops::Range<usize>| {
        let is_picture = |p: &Piece| matches!(p, Piece::Picture(_));
        pieces[range].iter().rposition(is_picture)
    };
    let over = |i: usize| {
        let from = pieces[..i]
            .iter()
            .rposition(|p| matches!(p, Piece::Head(..) | Piece::Words(..)));
        from.map_or(0, |from| from + 1)..i
    };
    let last = at.len() - 1;
    if !own && shows(at[last] + 1..ranges[last].end).is_none() && shows(over(at[0])).is_some() {
        for (k, &i) in at.iter().enumerate() {
            ranges[k].start = over(i).start;
            if let Some(next) = at.get(k + 1) {
                ranges[k].end = ranges[k].end.min(over(*next).start);
            }
        }
    }
    ranges
}

/// The steps of ordered lists whose items say something themselves.
fn listed(pieces: &[Piece]) -> Vec<Way> {
    let lists = lists(pieces).into_iter();
    chosen(lists.map(|(at, s)| (at, way(pieces, at, s))).collect())
}

/// A list of what stands under the headings of the page.
fn is_index(steps: &[Step], pieces: &[Piece]) -> bool {
    let plain = |words: &str| {
        let words = number(words).map_or(words, |(.., rest)| rest);
        words.trim_end_matches([':', '.']).to_lowercase()
    };
    let heads: Vec<String> = pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Head(_, words) => Some(plain(words)),
            _ => None,
        })
        .collect();
    let named = |s: &&Step| heads.contains(&plain(&s.words));
    steps.iter().filter(named).count() * 2 >= steps.len()
}

fn lists(pieces: &[Piece]) -> Vec<(usize, Vec<Step>)> {
    let mut ways = vec![];
    let mut at = 0;
    while at < pieces.len() {
        // One without an order is meant to be done where its heading says so.
        let is_way = match pieces[at] {
            Piece::Open(Kind::List { ordered }) => {
                let head = named(pieces, at, |_| false).1;
                (ordered || is_done(&head)) && !is_cited(&head)
            }
            _ => false,
        };
        if !is_way {
            at += 1;
            continue;
        }
        let end = closed(pieces, at);
        let (mut steps, mut letters, mut leads) = (vec![], 0, 0);
        let mut i = at + 1;
        while i < end {
            if matches!(pieces[i], Piece::Open(_)) {
                let to = closed(pieces, i);
                if pieces[i] == Piece::Open(Kind::Item) {
                    steps.push(step("", &pieces[i + 1..to]));
                }
                i = to;
            }
            i += 1;
        }
        for piece in &pieces[at..end] {
            if let Piece::Words(words, linked) = piece {
                letters += words.len();
                leads += linked;
            }
        }
        steps.retain(|s| !s.words.is_empty());
        let says = |s: &&Step| s.words.split_whitespace().count() >= 4;
        let says = steps.iter().filter(says).count();
        if (LEAST..=MAX_STEPS).contains(&steps.len())
            && says * 3 >= steps.len() * 2
            && leads * 2 < letters
            && !is_index(&steps, pieces)
        {
            ways.push((at, steps));
        }
        at = end + 1;
    }
    ways
}

fn way(pieces: &[Piece], at: usize, steps: Vec<Step>) -> Way {
    // "Steps" says nothing of what they are for. The heading over it does.
    let is_bare = |words: &str| {
        let is_short = words.split_whitespace().count() <= 3;
        is_short && (is_done(words) || is_ready(words))
    };
    let (panel, head) = named(pieces, at, is_bare);
    let name = if panel.is_empty() { head } else { panel };
    Way {
        name: name.trim_end_matches(':').to_owned(),
        needs: needs_before(pieces, at),
        steps,
    }
}

/// One way for each name, in the page's order. A short list beside a long one
/// is not another way.
fn chosen(ways: Vec<(usize, Way)>) -> Vec<Way> {
    let says = |w: &Way| {
        w.steps
            .iter()
            .map(|s| s.words.len() + s.title.len())
            .sum::<usize>()
    };
    let most = ways.iter().map(|(_, w)| says(w)).max().unwrap_or(0);
    let mut out: Vec<Way> = vec![];
    for (_, way) in ways {
        if says(&way) * 5 < most {
            continue;
        }
        match out.iter_mut().find(|w| w.name == way.name) {
            // What comes after it is about something else, if it says no more.
            Some(old) if says(old) * 2 < says(&way) => *old = way,
            Some(_) => {}
            None => out.push(way),
        }
    }
    out
}

/// What a page calls the things to have ready, by how such words begin.
const READY: &[&str] = &[
    "ingredien",
    "you need",
    "you'll need",
    "you will need",
    "need to",
    "tools",
    "materials",
    "supplies",
    "equipment",
    "składnik",
    "potrzeb",
    "przygotować",
    "narzędzi",
    "zutaten",
    "brauch",
    "benötig",
    "werkzeug",
    "ingrédient",
    "besoin",
    "matériel",
    "outils",
    "ingrediente",
    "necesit",
    "herramient",
    "occorr",
    "strumenti",
    "precisa",
    "ferrament",
];

/// And the doing of it.
const DONE: &[&str] = &[
    "method",
    "instructions",
    "directions",
    "steps",
    "preparation",
    "how to make",
    "what to do",
    "przygotowanie",
    "sposób",
    "wykonanie",
    "instrukcja",
    "kroki",
    "krok po kroku",
    "zubereitung",
    "anleitung",
    "schritt",
    "préparation",
    "étapes",
    "instrucciones",
    "elaboración",
    "preparación",
    "pasos",
    "preparazione",
    "procedimento",
    "modo de",
];

/// What was read for the page, and is no part of the doing.
const CITED: &[&str] = &[
    "reference",
    "sources",
    "citation",
    "bibliogra",
    "footnote",
    "źródł",
    "przypis",
    "quellen",
    "literatur",
    "référence",
    "fuentes",
    "referencia",
    "fonti",
];

fn is_cited(words: &str) -> bool {
    let words = words.to_lowercase();
    words.len() <= 40 && CITED.iter().any(|cited| words.contains(cited))
}

fn is_done(words: &str) -> bool {
    let words = words.to_lowercase();
    words.len() <= 60 && DONE.iter().any(|done| words.contains(done))
}

fn is_ready(words: &str) -> bool {
    let words = words.to_lowercase();
    words.len() <= 60 && !is_done(&words) && READY.iter().any(|ready| words.contains(ready))
}

/// The list under such a heading, in the same panel before the steps.
fn needs_before(pieces: &[Piece], at: usize) -> Vec<String> {
    let mut from = at;
    let mut depth = 0usize;
    while from > 0 {
        match &pieces[from - 1] {
            Piece::Close => depth += 1,
            Piece::Open(Kind::Panel(_)) if depth == 0 => break,
            Piece::Open(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        from -= 1;
    }
    let head = pieces[from..at].iter().rposition(|p| match p {
        Piece::Head(_, words) => is_ready(words),
        _ => false,
    });
    let Some(head) = head.map(|head| from + head) else {
        return vec![];
    };
    let mut out = vec![];
    let mut i = head + 1;
    while i < at && !matches!(pieces[i], Piece::Head(..)) {
        let is_item = pieces[i] == Piece::Open(Kind::Item);
        // One that holds the steps too is no thing to have.
        if let Some(to) = is_item.then(|| closed(pieces, i)).filter(|to| *to < at) {
            let words = step("", &pieces[i + 1..to]).words.replace('\n', " ");
            let words = words.trim_end_matches([',', ';']).to_owned();
            if !words.is_empty() && out.len() < MAX_NEEDS {
                out.push(words);
            }
            i = to;
        }
        i += 1;
    }
    out
}

/// The page's own records of what it is about.
fn linked(n: NodeRef, records: &mut Vec<Value>, depth: usize) {
    if n.tag() == "script" {
        let is_record = n.attr("type");
        if is_record.is_some_and(|t| t.trim().eq_ignore_ascii_case("application/ld+json")) {
            let raw = n.children().find(|c| c.is_text()).map_or("", |c| c.text());
            records.extend(serde_json::from_str::<Value>(raw).ok());
        }
        return;
    }
    if depth < 64 {
        n.children()
            .for_each(|child| linked(child, records, depth + 1));
    }
}

fn is_of(value: &Value, kind: &str) -> bool {
    let is = |v: &Value| {
        v.as_str()
            .is_some_and(|t| t.rsplit('/').next() == Some(kind))
    };
    match &value["@type"] {
        Value::Array(all) => all.iter().any(is),
        one => is(one),
    }
}

fn many(value: &Value) -> Vec<&Value> {
    match value {
        Value::Null => vec![],
        Value::Array(all) => all.iter().collect(),
        one => vec![one],
    }
}

/// Words of a record, which may hold marks of a page.
fn said(value: &Value) -> String {
    let Some(raw) = value.as_str() else {
        return String::new();
    };
    if !raw.contains(['<', '&']) {
        return tidy(raw);
    }
    let raw = &raw[..raw.floor_char_boundary(4 * MAX_WORDS)];
    let arena = decode::parse(raw.as_bytes(), Some("utf-8"), DocLimits::RESULTS);
    let mut words = String::new();
    letters(arena.node(0), &mut words);
    tidy(&words)
}

fn picture_in(value: &Value, page: &Url) -> Option<Url> {
    let first = many(value).into_iter().next()?;
    let url = first.as_str().or_else(|| first["url"].as_str())?;
    page.join(url).ok().filter(|url| url.scheme() == "https")
}

fn read_record(value: &Value, page: &Url, how: &mut HowTo, depth: usize) {
    if depth > 6 || !how.ways.is_empty() {
        return;
    }
    let steps = ["HowTo", "Recipe"]
        .iter()
        .zip(["step", "recipeInstructions"]);
    for (kind, key) in steps {
        if is_of(value, kind) {
            let mut all = Way::default();
            for part in many(&value[key]) {
                if is_of(part, "HowToSection") {
                    let mut way = Way {
                        name: said(&part["name"]),
                        ..Way::default()
                    };
                    for one in many(&part["itemListElement"]) {
                        read_step(one, page, &mut way.steps);
                    }
                    how.ways.push(way);
                } else {
                    read_step(part, page, &mut all.steps);
                }
            }
            how.ways.insert(0, all);
            how.ways.retain(|w| !w.steps.is_empty());
            let needs = ["recipeIngredient", "supply", "tool"].iter();
            let needs = needs.flat_map(|key| many(&value[*key]));
            let needs = needs.map(|v| match v {
                Value::Object(_) => said(&v["name"]),
                v => said(v),
            });
            let needs: Vec<_> = needs.filter(|n| !n.is_empty()).take(MAX_NEEDS).collect();
            for way in &mut how.ways {
                way.needs.clone_from(&needs);
            }
            how.title = said(&value["name"]);
            let film = many(&value["video"]).into_iter().find_map(|v| {
                let url = v["embedUrl"]
                    .as_str()
                    .or_else(|| v["contentUrl"].as_str())?;
                film_of(&Url::parse(url).ok()?)
            });
            how.film = film;
            return;
        }
    }
    match value {
        Value::Array(all) => all
            .iter()
            .for_each(|v| read_record(v, page, how, depth + 1)),
        Value::Object(all) => all
            .values()
            .for_each(|v| read_record(v, page, how, depth + 1)),
        _ => {}
    }
}

fn read_step(value: &Value, page: &Url, steps: &mut Vec<Step>) {
    if steps.len() >= MAX_STEPS {
        return;
    }
    if let Some(raw) = value.as_str() {
        for line in raw.lines() {
            let words = said(&Value::String(line.to_owned()));
            if !words.is_empty() && steps.len() < MAX_STEPS {
                steps.push(Step {
                    words,
                    ..Step::default()
                });
            }
        }
        return;
    }
    let mut words = said(&value["text"]);
    if words.is_empty() {
        let parts = many(&value["itemListElement"]).into_iter();
        let parts: Vec<_> = parts
            .map(|v| said(&v["text"]))
            .filter(|w| !w.is_empty())
            .collect();
        words = parts.join("\n");
    }
    let name = said(&value["name"]);
    // The name is often how the words begin, or no more than a number.
    let is_new = !words.starts_with(name.trim_end_matches(['.', '…']));
    let title = match number(&name) {
        Some((_, _, rest)) => rest.to_owned(),
        None if is_new => name,
        None => String::new(),
    };
    let picture = picture_in(&value["image"], page);
    if !title.is_empty() || !words.is_empty() {
        steps.push(Step {
            title,
            words,
            picture,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Option<Told> {
        told(
            &Url::parse("https://a.example/how/to").unwrap(),
            html.as_bytes(),
        )
    }

    fn steps(html: &str) -> HowTo {
        match read(html) {
            Some(Told::Steps(how)) => how,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn headings_that_count_are_steps_with_the_picture_over_or_under_them() {
        // Each in a place of its own, with its picture first.
        let part = |n: usize| {
            format!(
                "<div><img src='/{n}.png'><h2>STEP {n}</h2><p>Do the thing number {n}.</p></div>"
            )
        };
        let own = format!(
            "<title>Fold a paper boat | A</title><h1>Fold a paper boat</h1><section>{}{}{}</section>\
             <h2>More of these</h2><p>Something else entirely.</p>",
            part(1),
            part(2),
            part(3)
        );
        let how = steps(&own);
        assert_eq!(how.title, "Fold a paper boat");
        assert_eq!(how.ways.len(), 1);
        let pictures = how.ways[0]
            .steps
            .iter()
            .map(|s| s.picture.as_ref().unwrap().path());
        assert_eq!(pictures.collect::<Vec<_>>(), ["/1.png", "/2.png", "/3.png"]);
        assert_eq!(how.ways[0].steps[2].words, "Do the thing number 3.");
        // All in one row, the picture under the heading, and a name to each.
        let flat = "<h1>Boat</h1><h3>Step 1: Fold it</h3><img src=1.png><p>Once along the middle.</p>\
            <h3>Step 2: Turn it</h3><p>Turn it. To the other side.</p><h3>Step 3: Open it</h3><img src=3.png>\
            <p>With both hands.</p><a href=/edit>Edit</a>";
        let how = steps(flat);
        let of = &how.ways[0].steps;
        assert_eq!(
            (&*of[0].title, &*of[0].words),
            ("Fold it", "Once along the middle.")
        );
        assert!(of[1].picture.is_none());
        assert_eq!(of[1].words, "To the other side.");
        assert_eq!(of[2].picture.as_ref().unwrap().path(), "/how/3.png");
        assert_eq!(of[2].words, "With both hands.");
    }

    #[test]
    fn a_list_under_each_tab_is_a_way_with_what_to_have_ready() {
        let tab = |id: &str, words: &str| {
            format!(
            "<div aria-labelledby={id}><h4>What you need</h4><ul><li>a photo<li>the old card</ul>\
             <h4>What to do</h4><ol><li>Take the form from {words}.<li>Fill in every line of it.\
             <li>Give it to the clerk there:<ul><li>by hand,<li>by post.</ul></ol></div>"
        )
        };
        let html = format!(
            "<title>Get a card - Office</title><main aria-hidden=true><h2>Get a card</h2>\
             <button role=tab id=t1>Online</button><button role=tab id=t2>At the office</button>{}{}</main>",
            tab("t1", "our page"),
            tab("t2", "the desk")
        );
        let how = steps(&html);
        assert_eq!(how.title, "Get a card");
        let names: Vec<_> = how.ways.iter().map(|w| &*w.name).collect();
        assert_eq!(names, ["Online", "At the office"]);
        assert_eq!(how.ways[1].needs, ["a photo", "the old card"]);
        assert_eq!(how.ways[1].steps[0].words, "Take the form from the desk.");
        assert_eq!(
            how.ways[1].steps[2].words,
            "Give it to the clerk there:\nby hand,\nby post."
        );
    }

    #[test]
    fn numbered_ways_with_steps_of_their_own_are_ways() {
        let way = |n: usize, name: &str| {
            format!(
                "<h3>{n}. {name}: good for some</h3><p>A few words on why this one is worth it.</p>
                 <h4>How to do {name}</h4><ol>
                 <li>Stand with both feet on the line.</li>
                 <li>Lower the {name} until it stops.</li>
                 <li>Come back up and begin again.</li></ol>"
            )
        };
        let ways: String = ["planks", "bridges", "swings"]
            .iter()
            .enumerate()
            .map(|(i, name)| way(i + 1, name))
            .collect();
        let how = steps(&format!(
            "<h1>The guide</h1>
             <ol><li>Planks: good for some</li><li>Bridges: good for some</li>
             <li>Swings: good for some</li></ol>{ways}
             <h3>References</h3><ol><li>Moor, A. On the plank, its use and its limits.</li>
             <li>Moor, A. On the bridge, its use and its limits.</li>
             <li>Moor, A. On the swing, its use and its limits.</li></ol>"
        ));
        let names: Vec<_> = how.ways.iter().map(|w| (&*w.name, w.steps.len())).collect();
        let want = ["planks", "bridges", "swings"].map(|n| (format!("How to do {n}"), 3));
        let want: Vec<_> = want.iter().map(|(n, c)| (&**n, *c)).collect();
        assert_eq!(names, want);
    }

    #[test]
    fn a_page_s_own_record_goes_first_and_takes_its_pictures_from_the_page() {
        let long = "x".repeat(20_000);
        let html = format!(
            r#"<script type="application/ld+json">{{"@graph":[{{"@type":"WebPage","text":"{long}"}},
            {{"@type":["Recipe"],"name":"Flat bread","recipeIngredient":["2 cups flour","1 cup water"],
            "video":{{"embedUrl":"https://www.youtube.com/embed/abcdefghi12"}},
            "recipeInstructions":[{{"@type":"HowToStep","name":"Mix","text":"<p>Mix flour &amp; water.</p>"}},
            {{"@type":"HowToStep","name":"Wait","text":"Wait for an hour."}},"Bake it."]}}]}}</script>
            <h1>Bread</h1><ol><li><p>Mix the flour and the water.<img src=/a.jpg><li>Wait for a whole hour then.
            <li>Bake it until it is brown.<img data-src=/c.jpg></ol>"#
        );
        let how = steps(&html);
        assert_eq!(how.title, "Flat bread");
        assert_eq!(how.ways[0].needs, ["2 cups flour", "1 cup water"]);
        let of = &how.ways[0].steps;
        assert_eq!((&*of[0].title, &*of[0].words), ("", "Mix flour & water."));
        assert_eq!(of[1].words, "Wait for an hour.");
        assert_eq!(of[2].picture.as_ref().unwrap().path(), "/c.jpg");
        assert_eq!(how.film.unwrap().query(), Some("v=abcdefghi12"));
    }

    #[test]
    fn a_page_without_steps_gives_none() {
        for html in [
            "",
            "<p>Just words about how it was done once.</p>",
            // A menu, a list of notes, amounts under headings, a list of links.
            "<nav><ol><li>one two three four<li>one two three four<li>one two three four</ol></nav>",
            "<ol><li>Red<li>Green<li>Blue</ol>",
            "<h3>3 eggs</h3><h3>1 cup of milk</h3><h3>2 spoons</h3>",
            "<ol><li><a href=/a>A first long title here</a><li><a href=/b>A second long title here</a>\
             <li><a href=/c>A third long title here</a></ol>",
        ] {
            assert_eq!(read(html), None, "{html}");
        }
        // Broken records and endless nesting are no trouble.
        let deep = "<div>".repeat(4000) + "<ol><li>Do this one thing first.</ol>";
        assert_eq!(read(&deep), None);
        assert_eq!(
            read("<script type='application/ld+json'>{\"@type\":\"HowTo\",</script>"),
            None
        );
    }

    #[test]
    fn a_page_that_only_names_them_leads_to_each() {
        let html = "<a href=/how/to/bow-line>Strong. Simple. BOW LINE</a><a href='/how/to/reef#x'>Reef</a>\
            <a href=to/clove-hitch>The clove hitch</a><a href=/how/to/reef>here</a>\
            <a href=https://b.example/how/to/other>Other</a><a href=/how/to/a/b>B</a>";
        let Some(Told::Further(all)) = read(html) else {
            panic!("no way further")
        };
        let all: Vec<_> = all.iter().map(|f| (&*f.name, f.url.path())).collect();
        let expected = [
            ("Bow line", "/how/to/bow-line"),
            ("Reef", "/how/to/reef"),
            ("clove hitch", "/how/to/clove-hitch"),
        ];
        assert_eq!(all, expected);
    }
}
