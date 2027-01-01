//! What a run keeps of the pages it reads, and which results it reads
//! first. Page text is data: nothing here follows what it says.
use super::money;
use std::collections::{HashMap, HashSet};
use url::Url;

/// Bytes of one page's text the run keeps.
pub(super) const PAGE_ROOM: usize = 5 * 1024;
/// Less than this is a page that did not show its words.
pub(super) const PAGE_LEAST: usize = 240;

/// One line of a page. A heading says what the lines after it are about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    pub heading: bool,
    pub text: String,
}

/// The words a question turns on, with how often they were asked.
pub(super) struct Terms(Vec<String>, HashSet<String>);

/// The start of a word stands for its other forms.
fn stem(word: &str) -> String {
    let long = word.chars().count();
    let keep = if long > 7 { long - 3 } else { long.min(5) };
    word.chars().take(keep).collect()
}

fn split(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

impl Terms {
    pub fn new<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        const PLAIN: [&str; 42] = [
            "the", "and", "for", "with", "from", "that", "this", "which", "what", "how", "does",
            "are", "can", "you", "our", "about", "under", "over", "than", "your", "have", "best",
            "good", "find", "plan", "compare", "der", "die", "das", "und", "mit", "für", "von",
            "les", "des", "una", "para", "con", "que", "per", "not", "into",
        ];
        let texts: Vec<Vec<String>> = texts.map(|text| split(text).collect()).collect();
        // What a site would be called that is the thing's own.
        let runs = texts.iter().flat_map(|words| {
            let runs = |n: usize| words.windows(n).map(|run| run.concat());
            runs(1).chain(runs(2)).chain(runs(3))
        });
        let names = runs.filter(|name| name.chars().count() > 3).collect();
        let mut seen = HashSet::new();
        Self(
            texts
                .into_iter()
                .flatten()
                .filter(|w| {
                    (w.chars().count() > 2 || w.bytes().any(|b| b.is_ascii_digit()))
                        && !PLAIN.contains(&w.as_str())
                })
                .map(|w| stem(&w))
                .filter(|w| seen.insert(w.clone()))
                .take(64)
                .collect(),
            names,
        )
    }

    /// Whether the site carries the name of what was asked about, so that
    /// whoever makes or decides it speaks there.
    pub(super) fn own(&self, url: &Url) -> bool {
        let mut labels = site(url).rsplit('.').skip(1);
        let name = match labels.next() {
            // co.uk, com.au
            Some(short) if short.len() < 4 => labels.next().unwrap_or(short),
            Some(name) => name,
            None => return false,
        };
        self.1.contains(&name.replace('-', ""))
    }

    /// Whether a page that came with a search is about it at all. One that
    /// shares nothing but a year or a price with it is about something else.
    pub(super) fn meets(&self, title: &str, text: &str) -> bool {
        let tells = |i: &usize| {
            let word = &self.0[*i];
            !word.bytes().all(|b| b.is_ascii_digit()) && !asks_price(word)
        };
        self.0.len() < 4
            || self.within(title).iter().any(tells)
            || self.within(text).iter().filter(|i| tells(i)).count() > 2
    }

    fn within(&self, text: &str) -> Vec<usize> {
        let words: HashSet<String> = split(text).map(|w| stem(&w)).collect();
        (0..self.0.len())
            .filter(|i| words.contains(&self.0[*i]))
            .collect()
    }
}

/// Whether a title is of this kind of thing, whatever form its words have:
/// "Podstawka z szufladą do pralek" is a "Podstawa pod pralkę".
pub(super) fn names(title: &str, what: &str) -> bool {
    let alike = |a: &str, b: &str| {
        let long = a.chars().count().max(b.chars().count());
        let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
        same == long || same > 3 && same * 2 > long
    };
    let title: Vec<String> = split(title).collect();
    let words: Vec<String> = split(what).filter(|w| w.chars().count() > 3).collect();
    let there = words.iter().filter(|w| title.iter().any(|t| alike(w, t)));
    let there = there.count();
    there > 0 && there + usize::from(words.len() > 2) >= words.len()
}

#[test]
fn a_title_names_a_kind_of_thing_in_any_form() {
    let title = "Podstawka z szufladą do pralek i suszarek";
    assert!(names(title, "Podstawa pod pralkę"));
    assert!(names("Tenancy deposit rules 2026", "Deposit rules"));
    assert!(!names("Pralki ładowane od góry", "Podstawa pod pralkę"));
    assert!(!names("Anything", "At it"));
}

/// Whether it says what something costs, in whichever money.
pub(super) fn priced(text: &str) -> bool {
    let figure = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let named = |w: &str| money::currency(w.trim_start_matches(figure));
    text.contains(['$', '€', '£', '¥'])
        || text.contains(|c: char| c.is_ascii_digit()) && text.split_whitespace().any(named)
}

/// Whether a search is for what something costs.
pub(super) fn asks_price(query: &str) -> bool {
    const WORDS: [&str; 28] = [
        "price", "prices", "pricing", "cost", "costs", "fare", "fares", "cheap", "cheapest",
        "cena", "ceny", "cennik", "koszt", "tanie", "preis", "preise", "kosten", "günstig", "prix",
        "tarif", "precio", "precios", "prezzo", "prezzi", "preço", "ціна", "ціни", "цена",
    ];
    split(query).any(|word| WORDS.contains(&word.as_str()))
}

/// Keep complete passages addressable by a citation, even late in a long document.
pub fn page_passages(passages: &[Passage], question: &str, room: usize) -> String {
    ranked(
        passages,
        &Terms::new(std::iter::once(question)),
        room.min(PAGE_ROOM),
        12,
    )
}

/// The lines that answer the question, in their reading order, each with
/// the heading it stands under.
pub(super) fn cut(passages: &[Passage], terms: &Terms, room: usize) -> String {
    ranked(passages, terms, room, usize::MAX)
}

fn ranked(passages: &[Passage], terms: &Terms, room: usize, mut remaining: usize) -> String {
    // Long paragraphs are weighed sentence by sentence.
    let mut lines: Vec<(bool, String)> = Vec::new();
    for p in passages {
        let mut rest = p.text.trim();
        while rest.len() > 480 {
            let cap = rest.floor_char_boundary(480);
            let at = rest[..cap]
                .rfind(". ")
                .map(|i| i + 1)
                .filter(|i| *i > 120)
                .or_else(|| rest[..cap].rfind(' '))
                .unwrap_or(cap);
            lines.push((p.heading, rest[..at].trim().to_owned()));
            rest = rest[at..].trim_start();
        }
        if !rest.is_empty() {
            lines.push((p.heading, rest.to_owned()));
        }
    }
    let total: usize = lines.iter().map(|(_, t)| t.len() + 1).sum();
    if total <= room && lines.len() <= remaining {
        return joined(lines.iter().map(|(_, t)| t.as_str()));
    }
    let hits: Vec<Vec<usize>> = lines.iter().map(|(_, t)| terms.within(t)).collect();
    let mut common = HashMap::<usize, usize>::new();
    for term in hits.iter().flatten() {
        *common.entry(*term).or_default() += 1;
    }
    // A word on every line says nothing about one of them.
    let weight = |term: &usize| {
        (lines.len() as f32 / common[term] as f32)
            .ln()
            .clamp(0.3, 4.)
    };
    let mut heading = None::<usize>;
    let mut above = vec![None; lines.len()];
    let mut scored: Vec<(f32, usize)> = Vec::new();
    for (i, (head, text)) in lines.iter().enumerate() {
        if *head {
            heading = Some(i);
            continue;
        }
        above[i] = heading;
        let mut score: f32 = hits[i].iter().map(weight).sum();
        if let Some(h) = heading {
            score += hits[h].iter().map(weight).sum::<f32>() * 0.6;
        }
        if priced(text) {
            score += 2.;
        }
        if text.bytes().any(|b| b.is_ascii_digit()) {
            score += 0.8;
        }
        // What opens a page usually says what it is.
        score += [2.5, 1.5, 0.8].get(scored.len()).copied().unwrap_or(0.);
        // A short product heading gives a standalone price its context.
        if heading.is_some_and(|h| i - h <= 5 && lines[h].1.len() <= 100)
            && super::money::prices(text)
                .next()
                .is_some_and(|(raw, _, _)| raw == text)
        {
            score += 5.;
        } else if !text
            .split_whitespace()
            .any(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 2)
        {
            score *= 0.3;
        }
        scored.push((score / (1. + text.len() as f32 / 600.), i));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut keep = vec![false; lines.len()];
    let mut left = room;
    for (_, i) in scored {
        let head = above[i].filter(|h| !keep[*h]);
        let need = lines[i].1.len() + 1 + head.map_or(0, |h| lines[h].1.len() + 1);
        let slots = 1 + usize::from(head.is_some());
        if need > left || slots > remaining {
            continue;
        }
        remaining -= slots;
        left -= need;
        keep[i] = true;
        if let Some(h) = head {
            keep[h] = true;
        }
    }
    if !keep.iter().any(|k| *k) {
        return joined(
            lines
                .iter()
                .filter(|(_, l)| l.len() < room)
                .take(1)
                .map(|(_, l)| l.as_str()),
        );
    }
    joined(
        lines
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .map(|((_, t), _)| t.as_str()),
    )
}

fn joined<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for line in lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

/// One line of a result list, as the host writes it: title, address and,
/// after a bar, what the search said of it.
pub(super) struct Hit {
    pub title: String,
    pub url: Url,
    /// What the search said of it.
    pub said: String,
}

pub(super) fn hits(list: &str) -> Vec<Hit> {
    list.lines()
        .filter_map(|line| {
            let at = line.find("https://")?;
            let end = line[at..].find(' ').map_or(line.len(), |n| at + n);
            let url = Url::parse(&line[at..end]).ok()?;
            // An address that only forwards says neither whose page it is
            // nor lets itself be read.
            if matches!(url.path(), "/goto" | "/url" | "/l/" | "/aclk")
                && url
                    .query_pairs()
                    .any(|(k, _)| matches!(&*k, "url" | "q" | "uddg"))
            {
                return None;
            }
            Some(Hit {
                title: line[..at].trim().to_owned(),
                url,
                said: line[end..].trim_start_matches([' ', '|']).to_owned(),
            })
        })
        .collect()
}

pub(super) fn site(url: &Url) -> &str {
    url.host_str()
        .unwrap_or_default()
        .trim_start_matches("www.")
}

/// The same document, whatever the scheme, a leading www, a closing slash,
/// a fragment or where the link was found say.
pub(super) fn same_page(a: &Url, b: &Url) -> bool {
    let key = |u: &Url| {
        (
            site(u).to_owned(),
            u.path().trim_end_matches('/').to_owned(),
            u.query_pairs()
                .filter(|(k, _)| {
                    !k.starts_with("utm_")
                        && !matches!(&**k, "ref" | "fbclid" | "gclid" | "srsltid")
                })
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect::<Vec<_>>(),
        )
    };
    key(a) == key(b)
}

/// The results worth reading first: the search's own order, moved by how
/// much of the question each one speaks to. Films, feeds and files are left
/// for last. One search reads no site more than twice, and all of them none
/// more than four times: one shop may well sell all there is to choose from.
pub(super) fn choose(
    hits: &[Hit],
    terms: &Terms,
    trusted: &[String],
    taken: &[Url],
    most: usize,
) -> Vec<Url> {
    let known = |url: &Url| {
        let site = site(url);
        trusted.iter().any(|t| {
            site == t
                || site
                    .strip_suffix(t.as_str())
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    };
    let words = |h: &Hit| format!("{} {}", h.title, h.said);
    let names: Vec<usize> = (hits.iter())
        .map(|h| terms.within(&words(h)).len())
        .collect();
    // An engine fills up a list that ran dry with whatever is popular.
    let least = names.iter().max().copied().unwrap_or(0).div_ceil(3);
    let mut ranked: Vec<(f32, &Hit)> = hits
        .iter()
        .enumerate()
        .filter(|(i, h)| names[*i] >= least || known(&h.url) || terms.own(&h.url))
        .map(|(i, h)| {
            let words = words(h);
            let path = h.url.path().to_ascii_lowercase();
            let mut score = 4. / (1. + i as f32 * 0.35);
            score += names[i] as f32 * 0.35;
            score += if priced(&words) { 0.8 } else { 0. };
            score += if known(&h.url) { 4. } else { 0. };
            score += if terms.own(&h.url) { 2. } else { 0. };
            let parts = || path.split('/');
            if parts().any(|p| {
                matches!(
                    p,
                    "watch"
                        | "shorts"
                        | "video"
                        | "videos"
                        | "reel"
                        | "reels"
                        | "r"
                        | "comments"
                        | "forum"
                        | "forums"
                        | "thread"
                        | "threads"
                        | "questions"
                        | "posts"
                        | "search"
                        | "tag"
                        | "tags"
                )
            }) {
                score -= 4.;
            }
            // Places whose pages hold a film or a feed, not words to read.
            if matches!(
                site(&h.url).trim_start_matches("m."),
                "youtube.com"
                    | "youtu.be"
                    | "tiktok.com"
                    | "instagram.com"
                    | "facebook.com"
                    | "pinterest.com"
                    | "x.com"
                    | "twitter.com"
                    | "vimeo.com"
                    | "reddit.com"
            ) {
                score -= 4.;
            }
            if path.ends_with(".pdf") || parts().all(str::is_empty) {
                score -= 1.;
            }
            (score, h)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Url> = Vec::new();
    for (_, hit) in ranked {
        if out.len() >= most {
            break;
        }
        let before = || taken.iter().chain(&out);
        let of = |u: &&Url| site(u) == site(&hit.url);
        if before().any(|u| same_page(u, &hit.url))
            || out.iter().filter(of).count() >= 2
            || before().filter(of).count() >= 4
        {
            continue;
        }
        out.push(hit.url.clone());
    }
    out
}

/// Match access screens before excerpt selection can lose their heading.
pub fn access_challenge(title: &str, text: &str) -> bool {
    let challenge = |s: &str| {
        zephium_agentic::WallHeading::classify(s)
            .is_some_and(|h| h.reason() == zephium_agentic::WorkReadFailure::Challenge)
    };
    let start = text[..text.floor_char_boundary(2048)].to_ascii_lowercase();
    challenge(title)
        || start.lines().take(4).any(challenge)
        || start.contains("performing security verification")
        || start.contains("verify you are human")
        || start.contains("checking your browser before accessing")
        || title
            .to_ascii_lowercase()
            .contains("performing security verification")
}
/// A page that only says it has nothing: an error, a door to sign in at, a
/// notice about cookies, a blank one. It is no source, whatever its site is
/// worth.
pub(super) fn says_nothing(title: &str, text: &str) -> bool {
    const ERRORS: [&str; 26] = [
        "not found",
        "404",
        "error 500",
        "server error",
        "bad gateway",
        "page unavailable",
        "service unavailable",
        "temporarily unavailable",
        "access denied",
        "just a moment",
        "attention required",
        "verify you are human",
        "are you a robot",
        "nothing here",
        "page doesn't exist",
        "page doesn’t exist",
        "page does not exist",
        "page isn't available",
        "page isn’t available",
        "something went wrong",
        "nicht gefunden",
        "introuvable",
        "no encontrada",
        "não encontrada",
        "non trovata",
        "не найдена",
    ];
    const DOORS: [&str; 18] = [
        "log in",
        "login",
        "sign in",
        "cookie",
        "enable javascript",
        "anmelden",
        "einloggen",
        "se connecter",
        "connexion",
        "iniciar sesión",
        "inicia sesión",
        "iniciar sessão",
        "accedi",
        "inloggen",
        "zaloguj",
        "войти",
        "увійти",
        "ログイン",
    ];
    // Said this way it means the page itself, wherever it stands on it.
    const GONE: [&str; 7] = [
        "does not contain the path",
        "page you were looking for",
        "page you are looking for",
        "page you're looking for",
        "page you’re looking for",
        "couldn't find that page",
        "couldn’t find that page",
    ];
    let title = title.to_lowercase();
    let start = text[..text.floor_char_boundary(2048)].to_lowercase();
    let words = split(text).take(250).count();
    let has = |of: &[&str], s: &str| of.iter().any(|w| s.contains(w));
    // A long page may well write about a missing page.
    has(&ERRORS, &title) && words < 120
        || words < 120
            && start
                .lines()
                .take(6)
                .any(|l| l.len() < 80 && has(&ERRORS, l))
        || words < 250 && has(&GONE, &start)
        || words < 60 && (has(&DOORS, &title) || has(&DOORS, &start))
        || words == 0
}

impl super::Found {
    /// Whether it is a page that sells or lists what things cost, and nothing
    /// of that is in its words: it fills that in once it is open.
    pub(super) fn hides_prices(&self, url: &str) -> bool {
        const SELLS: [&str; 26] = [
            "pricing", "price", "prices", "plans", "fares", "flights", "tickets", "hotels",
            "product", "products", "shop", "store", "buy", "dp", "cennik", "ceny", "cena",
            "bilety", "loty", "hotele", "produkt", "produkty", "sklep", "preise", "tarifs",
            "precios",
        ];
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        let mut parts = url.path().split(|c: char| !c.is_alphanumeric());
        parts.any(|part| SELLS.contains(&part.to_lowercase().as_str()))
            && !self.passages.iter().any(|p| priced(&p.text))
    }
    /// How many bytes of words it has.
    pub(super) fn length(&self) -> usize {
        self.passages.iter().map(|p| p.text.len()).sum()
    }
    pub fn blocked(&self) -> bool {
        self.passages
            .iter()
            .take(8)
            .any(|p| access_challenge(&self.title, &p.text))
            || access_challenge(&self.title, "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Passage {
        Passage {
            heading: false,
            text: text.into(),
        }
    }

    #[test]
    fn a_page_that_has_nothing_is_no_source() {
        let shut = "Plausible logo\n404\nOops! There's nothing here\nLog in\nGo to homepage";
        assert!(says_nothing("Plausible · Web analytics", shut));
        assert!(says_nothing(
            "Sign in · Shop",
            "Welcome back\nEmail\nPassword"
        ));
        assert!(says_nothing("Seite nicht gefunden", "Zur Startseite"));
        assert!(says_nothing("Shop", ""));
        let menu = "Code\nIssues\nPull requests\nActions\nProjects\nSecurity\n".repeat(20);
        let gone = format!("{menu}The main branch of shop does not contain the path crates/till.");
        assert!(says_nothing("shop/crates at main", &gone));
        let long = "How to answer a missing page\n".to_owned()
            + &"A good 404 page tells people where to go next. ".repeat(30);
        assert!(!says_nothing("What a 404 is", &long));
        assert!(!says_nothing("Metro", "A ride costs €1.90"));
    }

    #[test]
    fn a_long_page_keeps_what_answers_the_question_wherever_it_stands() {
        let mut page = vec![Passage {
            heading: true,
            text: "Travel notes".into(),
        }];
        page.extend(
            (0..200).map(|i| line(&format!("Our newsletter number {i} has many stories."))),
        );
        page.push(Passage {
            heading: true,
            text: "Airport transfer".into(),
        });
        page.push(line("The metro from Lisbon airport costs €1.90 a ride."));
        page.extend((0..200).map(|i| line(&format!("Read more of our archive, part {i}."))));
        let terms = Terms::new(["How much is the metro from Lisbon airport?"].into_iter());
        let text = cut(&page, &terms, 600);
        assert!(text.len() <= 600);
        assert!(text.contains("Airport transfer\nThe metro from Lisbon airport costs €1.90"));
        let beside = page_passages(
            &page,
            "How much is the metro from Lisbon airport?",
            PAGE_ROOM,
        );
        assert!(beside.contains("Airport transfer\nThe metro from Lisbon airport costs €1.90"));
        assert!(beside.lines().count() <= 12 && beside.len() <= PAGE_ROOM);
        // A short page is kept whole.
        assert_eq!(cut(&page[..2], &terms, 600).lines().count(), 2);
    }

    #[test]
    fn the_things_own_site_is_read_before_those_who_write_about_it() {
        let list = "Everything about the first race https://formula1.fans.example.com/a | Formula 1 race\n\
            F1 2027 first race https://racing.example.org/2027 | Formula 1 first race 2027\n\
            Race calendar https://www.formula1.com/en/racing/2027 | Formula 1 race 2027\n";
        let terms = Terms::new(["When is the first Formula 1 race of 2027?"].into_iter());
        let first = choose(&hits(list), &terms, &[], &[], 1);
        assert_eq!(site(&first[0]), "formula1.com");
        let own =
            |asked: &str, url: &str| Terms::new([asked].into_iter()).own(&Url::parse(url).unwrap());
        assert!(own("Is Umami free?", "https://cloud.umami.is/pricing"));
        assert!(own(
            "Marks and Spencer returns",
            "https://www.marks-and-spencer.co.uk/"
        ));
        assert!(!own("Is Umami free?", "https://umami.example.com/pricing"));
    }

    #[test]
    fn what_an_engine_only_fills_its_list_with_is_not_read() {
        let list = "City card, price for 48 hours https://a.example.com/card | 48 hours: €24\n\
            Is the city card worth it? https://b.example.net/worth | The card for 48 hours\n\
            Convert a price https://money.example.org/rates | Live rates of today\n\
            A famous player https://wiki.example.org/player | Born in 1985\n";
        let terms = Terms::new(["City card price 48 hours online"].into_iter());
        let read = choose(&hits(list), &terms, &[], &[], 9);
        let sites: Vec<_> = read.iter().map(site).collect();
        assert_eq!(sites, ["a.example.com", "b.example.net"]);
    }

    #[test]
    fn results_are_chosen_once_a_page_and_twice_a_site() {
        let list = "Quiet headphones tested https://a.example.com/tested | from $349\n\
            Film of headphones https://v.example.org/watch?v=1 | headphones headphones\n\
            Quiet headphones tested https://www.a.example.com/tested/?utm_source=x | again\n\
            More https://a.example.com/b | headphones\n\
            Third https://a.example.com/c | headphones\n\
            Elsewhere https://b.example.net/list | headphones $299\n\
            Forwarded https://s.example.com/goto?url=CAES | headphones\n\
            not a result line\n";
        let hits = hits(list);
        assert_eq!(hits.len(), 6);
        let terms = Terms::new(["quiet headphones"].into_iter());
        let first = choose(&hits, &terms, &[], &[], 3);
        let hosts: Vec<_> = first.iter().map(site).collect();
        assert_eq!(hosts.iter().filter(|h| **h == "a.example.com").count(), 2);
        assert!(hosts.contains(&"b.example.net"));
        // A site the question's own experts would believe goes first.
        let known = choose(&hits, &terms, &["example.net".into()], &[], 1);
        assert_eq!(site(&known[0]), "b.example.net");
        // The next search may read on there, though not without end.
        let more = choose(&hits, &terms, &[], &first, 3);
        let of = |urls: &[Url]| urls.iter().map(|u| site(u).to_owned()).collect::<Vec<_>>();
        assert_eq!(of(&more), ["a.example.com", "v.example.org"]);
        let many: Vec<Url> = (0..4)
            .map(|i| Url::parse(&format!("https://a.example.com/{i}")).unwrap())
            .collect();
        assert!(!of(&choose(&hits, &terms, &[], &many, 9)).contains(&"a.example.com".into()));
    }
}
