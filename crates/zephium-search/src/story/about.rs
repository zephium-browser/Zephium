//! The subject: which result is the thing itself, and what is worth saying
//! about it.

use super::sort::{is_film, is_listing, is_shop, is_talk, Sorted};
use super::words::{self, defines, describes, head, host, joined, label, names};
use super::{who, About};
use crate::{Detail, Hit, Item, Kind, Mode, Money, Picture, Value};
use url::Url;

/// What people want to know first, for whatever kind of thing has it. Earlier
/// is more wanted.
const WANTED: [(&str, &str); 53] = [
    ("born", "Born"),
    ("died", "Died"),
    ("occupation", "Known as"),
    ("occupations", "Known as"),
    ("known for", "Known for"),
    ("title", "Role"),
    ("employer", "Works at"),
    ("employers", "Works at"),
    ("education", "Studied"),
    ("net worth", "Worth"),
    ("country", "Country"),
    ("population", "Population"),
    ("population metro", "With suburbs"),
    ("founded", "Founded"),
    ("founder", "Founded by"),
    ("founders", "Founded by"),
    ("parent", "Part of"),
    ("owner", "Owned by"),
    ("settlement", "Settled"),
    ("industry", "Field"),
    ("headquarters", "Home"),
    ("number of employees", "People"),
    ("revenue", "Revenue"),
    ("net income", "Profit"),
    ("traded as", "Traded as"),
    ("developer", "Made by"),
    ("developers", "Made by"),
    ("original author", "Made by"),
    ("manufacturer", "Made by"),
    ("initial release", "First released"),
    ("release", "First released"),
    ("release date", "Released"),
    ("stable release", "Latest"),
    ("operating system", "Runs on"),
    ("platform", "Runs on"),
    ("written in", "Written in"),
    ("license", "Licence"),
    ("directed by", "Directed by"),
    ("starring", "With"),
    ("running time", "Length"),
    ("genre", "Genre"),
    ("author", "By"),
    ("language", "Language"),
    ("languages", "Language"),
    ("capital", "Capital"),
    ("currency", "Currency"),
    ("area", "Area"),
    ("elevation", "Height"),
    ("mayor", "Mayor"),
    ("time zone", "Time"),
    ("type", "Kind"),
    ("products", "Makes"),
    ("key people", "Led by"),
];

const MAX_FACTS: usize = 5;
/// Where the facts are what was asked for.
const MANY_FACTS: usize = 8;

/// A value as short as it can be said.
fn plain(value: &str) -> String {
    let value = value
        .replace("US$-", "-$")
        .replace("US$ ", "$")
        .replace("US$", "$")
        .replace("km2", "km²")
        .replace("m2", "m²");
    let mut value = value.trim();
    // "v1.104 / 16 December 2025" and "San Francisco, California, U.S."
    if let Some((first, _)) = value.split_once(" / ") {
        value = first;
    }
    if let Some((first, _)) = value.split_once(" (")
        && first.len() >= 2
    {
        value = first;
    }
    let commas: Vec<&str> = value.split(", ").collect();
    if commas.len() > 3 {
        return commas[..3].join(", ");
    }
    words::shorten(value, 44)
}

fn facts(table: &[(String, String)], name: &str, most: usize) -> Vec<(String, String)> {
    let mut found: Vec<(usize, String, String)> = Vec::new();
    for (raw, value) in table {
        let raw = raw.trim_start_matches(['•', ' ']).to_lowercase();
        let Some(at) = WANTED.iter().position(|(n, _)| *n == raw) else {
            continue;
        };
        let label = WANTED[at].1;
        let (label, value) = match value.split_once('-') {
            Some((sign, rest)) if raw == "net income" && sign.ends_with('$') => {
                ("Loss", format!("{sign}{rest}"))
            }
            _ => (label, value.clone()),
        };
        let value = value.as_str();
        // Names one after another with nothing between them say nothing.
        if raw.starts_with("founder") && value.split(' ').count() > 4 && !value.contains(',') {
            continue;
        }
        let value = match raw.as_str() {
            "born" | "died" => words::day(value).unwrap_or_else(|| plain(value)),
            _ => plain(value),
        };
        if value.is_empty()
            || joined(&value) == joined(name)
            || found.iter().any(|(_, l, _)| l == label)
        {
            continue;
        }
        found.push((at, label.to_owned(), value));
    }
    found.sort_by_key(|(at, ..)| *at);
    found.truncate(most);
    found.into_iter().map(|(_, l, v)| (l, v)).collect()
}

/// "338.00 USD" as it is written on a price tag.
pub fn price(money: &Money) -> String {
    let (whole, part) = money.amount.split_once('.').unwrap_or((&money.amount, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) && c.is_ascii_digit() {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let part = match part.trim_end_matches('0') {
        "" => String::new(),
        one if one.len() == 1 => format!(".{one}0"),
        more => format!(".{}", &more[..2.min(more.len())]),
    };
    let sign = match money.currency.as_str() {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "INR" => "₹",
        "UAH" => "₴",
        other => return format!("{grouped}{part} {other}"),
    };
    format!("{sign}{grouped}{part}")
}

fn reference(url: &Url) -> bool {
    matches!(host(url), "wikipedia.org" | "britannica.com") || host(url).ends_with(".wikipedia.org")
}

/// How surely this page is the thing that was searched for.
fn score(sorted: &Sorted, hit: &Hit, rank: usize) -> i32 {
    let item = &hit.first.item;
    let whole: String = sorted.query.concat();
    let site = joined(label(&item.url));
    let title = words::title(&item.title, &item.url, None);
    let named = joined(head(&title)) == whole;
    let root = item.url.path().trim_matches('/').is_empty();
    let mut score = 0;
    if site == whole {
        score += if root { 120 } else { 70 };
    } else if sorted.query.len() > 1
        && sorted.query.contains(&site)
        && (names(&item.title, &sorted.query) || root && joined(head(&title)) == site)
    {
        score += 60;
    }
    if reference(&item.url) && named {
        score += 60;
    } else if named {
        score += 30;
    }
    let last = item.url.path().trim_matches('/').rsplit('/').next();
    if last.is_some_and(|l| joined(l) == whole) {
        score += 12;
    }
    if is_listing(&item.url) {
        score -= 50;
    }
    if is_shop(&item.url) {
        score -= 20;
    }
    if sorted.official(hit) {
        score += 15;
    }
    score - rank.min(10) as i32
}

const SURE: i32 = 25;

fn from_item(sorted: &Sorted, item: &Item, about: &mut About) {
    about.id = Some(item.id.clone());
    about.url = Some(item.url.clone());
    about.source = sorted.source(item);
    about.icon = item.site.icon.clone();
}

pub(super) fn about(sorted: &mut Sorted) -> About {
    let request = sorted.subject.request();
    let engine = sorted.subject.engine().is_some();
    let words_only = || About {
        name: request.query.clone(),
        ..Default::default()
    };
    if engine
        && (sorted.looking()
            || sorted.pages.is_empty()
            || request.mode != Mode::People
                && zephium_map::read_query(&request.query).is_ok_and(|q| {
                    !matches!(q.kind(), zephium_map::query::QueryKind::Place { .. })
                })
            || sorted.query.len() > 1
                && sorted
                    .query
                    .iter()
                    .any(|w| matches!(w.as_str(), "weekend" | "itinerary")))
    {
        return words_only();
    }
    let query = words::asked(&request.query, request.mode).0;
    let query = if engine {
        query
    } else {
        words::spelled(&query, titles(sorted))
    };
    let mut about = About {
        name: query.clone(),
        waiting: sorted.looking(),
        ..Default::default()
    };
    if let Some(entity) = sorted.subject.entity() {
        entity_about(sorted, entity, &mut about);
        return about;
    }
    // Until the pages are in, the pictures cannot say what this is about.
    if sorted.looking() || sorted.pages.is_empty() {
        return about;
    }
    // A product type can be in the person's language while the home
    // page is in another. Require the leading title and host to agree.
    if engine
        && sorted.query.len() == 2
        && let Some(first) = sorted.pages.first()
    {
        let home = &first.first.item;
        let site = joined(label(&home.url));
        if home.url.path() == "/"
            && sorted.query.contains(&site)
            && words::tokens(&home.title).first() == Some(&site)
            && sorted.query.iter().any(|w| {
                w != &site
                    && matches!(
                        w.as_str(),
                        "browser" | "przeglądarka" | "navegador" | "navigateur"
                    )
            })
        {
            sorted.query = vec![site];
        }
    }
    let now = &*sorted;
    let best = |only: &dyn Fn(&Item) -> bool| {
        now.pages
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, h)| only(&h.first.item))
            .map(|(i, h)| (score(now, h, i), h))
            .filter(|(score, _)| *score >= SURE)
            .max_by_key(|(score, _)| *score)
            .map(|(_, h)| h)
    };
    // Someone's film about a thing is not the thing.
    let official = sorted
        .pages
        .iter()
        .copied()
        .find(|h| sorted.official(h) && !is_talk(&h.first.item.url));
    let catalog = crate::catalog::exact(&request.query);
    let known = crate::known_site(&request.query);
    // A project may use its short name alone ("rust gpui" → "GPUI").
    // Require another site to name it in a path, e.g. a package registry.
    let project = |item: &Item| {
        let site = joined(label(&item.url));
        item.url.path() == "/"
            && site.len() >= 3
            && sorted.query.contains(&site)
            && joined(head(&item.title)) == site
            && sorted.pages.iter().any(|other| {
                let url = &other.first.item.url;
                label(url) != label(&item.url)
                    && url
                        .path_segments()
                        .is_some_and(|mut parts| parts.any(|part| part.eq_ignore_ascii_case(&site)))
            })
    };
    let own = official.or_else(|| {
        best(&|i| {
            let site = joined(label(&i.url));
            (!engine || crate::catalog::compatible(&catalog, &request.query, &i.url))
                && known
                    .as_ref()
                    .is_none_or(|(_, url)| crate::matches_site(&i.url, url))
                && !reference(&i.url)
                && !is_film(&i.url)
                && (!engine
                    || !is_shop(&i.url)
                        && !is_talk(&i.url)
                        && (sorted.query.contains(&site) || site == sorted.query.concat())
                        && (names(&i.title, &sorted.query) || known.is_some() || project(i)))
        })
    });
    let whole = sorted.query.concat();
    // The encyclopedia's page may only have come with its picture.
    let told = best(&|i| reference(&i.url)).or_else(|| {
        sorted.images.iter().copied().find(|h| {
            let item = &h.first.item;
            let title = words::title(&item.title, &item.url, None);
            reference(&item.url) && joined(head(&title)) == whole
        })
    });
    // A maker's page among the pictures stands in for a product's own page.
    let maker = (!engine && own.is_none() && (sorted.is_product() || told.is_none()))
        .then(|| {
            sorted.images.iter().copied().find(|h| {
                sorted.query.contains(&joined(label(&h.first.item.url)))
                    && names(&h.first.item.title, &sorted.query)
            })
        })
        .flatten();
    let own = match (own, told) {
        // "Lisbon" is the city, not a page that happens to be called so.
        (Some(own), Some(_))
            if official.is_none()
                && !names(&own.first.item.title, &sorted.query)
                && joined(label(&own.first.item.url)) != sorted.query.concat() =>
        {
            None
        }
        (own, _) => own.or(maker),
    };
    let numbered = engine
        && sorted
            .query
            .iter()
            .any(|q| q.contains(|c: char| c.is_ascii_digit()));
    let mut offers = sorted
        .pages
        .iter()
        .map(|h| &h.first.item)
        .filter(|i| numbered && is_shop(&i.url) && names(&i.title, &sorted.query));
    let offer = offers.next();
    let Some(main) = own.or(told) else {
        // With no identifiable maker page, two independent sellers and
        // a matching review can still identify a model. Cite the review.
        if let Some(first) = offer
            && offers.any(|i| label(&i.url) != label(&first.url))
            && let Some(review) = sorted.pages.iter().map(|h| &h.first.item).find(|i| {
                !is_shop(&i.url)
                    && !is_talk(&i.url)
                    && names(&i.title, &sorted.query)
                    && words::tokens(&i.title).iter().any(|w| w == "review")
            })
        {
            from_item(sorted, review, &mut about);
            about.model = true;
            about.name = words::spelled(&query, titles(sorted));
            about.pictures.extend(review.picture.clone());
            sorted.taken.insert(review.id.clone());
            return about;
        }
        if engine {
            return words_only();
        }
        if sorted.mode() == Mode::Shopping {
            for_sale(sorted, &mut about);
        } else {
            answer(sorted, &mut about);
        }
        return about;
    };
    // A reference with the same spelling is not evidence that it is
    // describing the owner of the selected site.
    let model_reference = told.filter(|hit| {
        numbered
            && own.is_some()
            && joined(&words::title(
                &hit.first.item.title,
                &hit.first.item.url,
                None,
            )) == whole
    });
    let told = told.filter(|_| own.is_none());
    let item = &main.first.item;
    from_item(sorted, item, &mut about);
    about.name = name(sorted, item, told.map(|h| &h.first.item), &query);
    if engine && joined(&about.name) != joined(label(&item.url)) {
        about.name = words::spelled(
            &about.name,
            sorted.pages.iter().map(|h| h.first.item.title.as_str()),
        );
    }

    let detail = |hit: Option<&Hit>| hit.and_then(|h| sorted.details.get(&h.first.item.url));
    let (own_detail, told_detail) = (detail(own), detail(told));
    let unread =
        |hit: Option<&Hit>| hit.is_some_and(|h| !sorted.details.answered(&h.first.item.url));
    about.waiting = unread(own) || unread(told);
    about.icon = about
        .icon
        .or_else(|| detail(Some(main)).and_then(|d| d.icon.clone()));

    let said = |hit: Option<&Hit>| hit.and_then(|h| h.first.item.text.clone());
    let lead = |d: Option<&Detail>| d.and_then(|d| d.lead.clone());
    let text = |d: Option<&Detail>| d.and_then(|d| d.text.clone());
    let told_text = [lead(told_detail), text(told_detail), said(told)];
    let own_text = [text(own_detail), said(own), lead(own_detail)];
    // The encyclopedia says what a thing is; its maker says why to want it.
    let mut tells: Vec<String> = told_text.into_iter().flatten().collect();
    tells.extend(own_text.into_iter().flatten());
    about.text = tells
        .iter()
        .find(|t| describes(t, &about.name) && defines(t))
        // An article may call a person by a longer name.
        .or_else(|| tells.first().filter(|t| told.is_some() && defines(t)))
        .map(|t| {
            words::brief(
                &words::unspoken(&capital(&started(&words::tidy(t), &about.name))),
                210,
            )
        })
        .or_else(|| {
            if own.is_none() {
                overheard(sorted)
            } else {
                None
            }
        });

    if let Some(d) = told_detail {
        let most = match sorted.mode() {
            Mode::Companies | Mode::People => MANY_FACTS,
            _ => MAX_FACTS,
        };
        about.facts = facts(&d.facts, &about.name, most);
        about.leaders = who::leaders(&d.facts);
    }
    if sorted.is_product() || maker.is_some() {
        product(sorted, own_detail, &mut about);
    }
    about.parts = own_detail
        .filter(|_| !is_shop(&item.url) && item.kind != Kind::Image)
        .map(|d| d.parts.clone())
        .unwrap_or_default();
    if sorted.mode() == Mode::Companies {
        // Whether they take people on is asked of a company first.
        let works = |p: &crate::Part| {
            let said = format!("{} {}", p.name, p.url.path()).to_lowercase();
            !["career", "jobs", "hiring"]
                .iter()
                .any(|w| said.contains(w))
        };
        about.parts.retain(works);
        if let Some(url) = own_detail.and_then(|d| d.openings.clone()) {
            let name = "Open roles".to_owned();
            about.parts.insert(0, crate::Part { name, url });
        }
    }
    if own.is_some() && (engine || sorted.official(main)) {
        // A manual need not repeat the model. A title naming a model
        // must agree on its generation too, even on the maker's site.
        let numbered = |s: &str| s.contains(|c: char| c.is_ascii_digit());
        let model: Vec<_> = sorted
            .query
            .iter()
            .filter(|w| {
                numbered(w)
                    || matches!(
                        w.as_str(),
                        "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
                    )
            })
            .cloned()
            .collect();
        let check_model = engine && model.iter().any(|w| numbered(w));
        let home = zephium_map::SiteKey::from_url(&item.url);
        for hit in &sorted.pages {
            let page = &hit.first.item;
            if page.id != item.id
                && home.is_some()
                && home == zephium_map::SiteKey::from_url(&page.url)
                && !is_talk(&page.url)
                && !is_film(&page.url)
                && (engine || hit.first.evidence == crate::Evidence::SiteLink)
                && (!check_model || !numbered(&page.title) || names(&page.title, &model))
                && about.parts.len() < zephium_map::results::MAX_RESULTS
            {
                let item = &hit.first.item;
                about.parts.push(crate::Part {
                    name: item.title.clone(),
                    url: item.url.clone(),
                });
                sorted.taken.insert(item.id.clone());
            }
        }
    } else {
        about.parts.truncate(crate::detail::MAX_PARTS);
    }
    if let Some(article) = model_reference {
        let reference = &article.first.item;
        about.parts.push(crate::Part {
            name: sorted
                .source(reference)
                .unwrap_or_else(|| reference.title.clone()),
            url: reference.url.clone(),
        });
        sorted.taken.insert(reference.id.clone());
    }
    if about.text.is_none() {
        about.text = item.text.as_deref().map(|text| words::brief(text, 210));
    }
    if engine {
        about.end = item.published.as_deref().and_then(words::when);
    }
    about.official = crate::catalog::compatible(&catalog, &request.query, &item.url)
        && own.is_some()
        && item.kind == Kind::Web
        && !reference(&item.url)
        && (official.is_some()
            || known.is_some()
            || project(item)
            || sorted.query.contains(&joined(label(&item.url)))
                && names(&item.title, &sorted.query));
    if about.official {
        if offer.is_some() {
            about.model = true;
            if let Some((model, description)) = item.title.split_once(" - ")
                && names(model, &sorted.query)
                && description.split_whitespace().count() >= 3
            {
                about.text = Some(words::brief(description, 100));
            }
        }
        if let Some(site) = catalog
            .iter()
            .find(|s| crate::catalog::agrees(**s, &item.url))
        {
            about.kind = Some(site.kind);
            about.places = site.accounts().collect();
        }
        crate::detail::organize(&mut about.parts);
        if let Some(d) = own_detail {
            about.add_links(d)
        }
    }
    sorted.separate_images(&about);
    about.pictures = pictures(sorted, main, own_detail, told_detail);

    for hit in [own, told].into_iter().flatten() {
        sorted.taken.insert(hit.first.item.id.clone());
    }
    if told.is_some() {
        // The same article in another language tells nothing more.
        for hit in &sorted.pages {
            let item = &hit.first.item;
            let same = item
                .text
                .as_deref()
                .is_some_and(|t| names(t, &sorted.query));
            if reference(&item.url) && same {
                sorted.taken.insert(item.id.clone());
            }
        }
    }
    about
}

/// What others say of it, when its own page says nothing.
fn overheard(sorted: &Sorted) -> Option<String> {
    let last = sorted.query.last()?;
    let whole = sorted.query.concat();
    let pages = || {
        sorted.pages.iter().filter_map(|h| {
            let item = &h.first.item;
            let detail = sorted.details.get(&item.url);
            item.text
                .as_deref()
                .or(detail.and_then(|d| d.text.as_deref()))
        })
    };
    let last = std::slice::from_ref(last);
    // "GPUI, Zed's UI framework" says what it is, whatever else it is about.
    if let Some(said) = pages().find_map(|t| words::introduced(t, &whole)) {
        return Some(said);
    }
    // "GPUI Kit is…" speaks of something else.
    pages()
        .filter_map(|t| words::remark(t, last))
        .find(|t| words::opens_with(t, &last[0]) && defines(t))
}

/// A snippet often starts after the name it speaks of: "is the capital of…".
fn started(text: &str, name: &str) -> String {
    if ["is ", "are ", "was "].iter().any(|v| text.starts_with(v)) {
        format!("{name} {text}")
    } else {
        text.to_owned()
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// How the thing writes its own name.
fn name(sorted: &Sorted, item: &Item, told: Option<&Item>, query: &str) -> String {
    let wanted: String = sorted.query.concat();
    let titles = [Some(item), told];
    for item in titles.into_iter().flatten() {
        let title = words::title(&item.title, &item.url, None);
        let front = head(&title);
        if joined(front) == wanted {
            return front.to_owned();
        }
        // The words as the title spells them: "Sony WH-1000XM6 Wireless…".
        let mut seen = String::new();
        for (at, word) in front.split_inclusive(' ').scan(0, |at, w| {
            *at += w.len();
            Some((*at, w))
        }) {
            seen.push_str(&joined(word));
            if seen == wanted {
                return front[..at].trim().to_owned();
            }
            if !wanted.starts_with(&seen) {
                break;
            }
        }
    }
    query.to_owned()
}

fn pictures(
    sorted: &Sorted,
    main: &Hit,
    own: Option<&Detail>,
    told: Option<&Detail>,
) -> Vec<Picture> {
    let item = &main.first.item;
    let mut out: Vec<Picture> = Vec::new();
    let mut add = |picture: Option<Picture>| {
        if let Some(picture) = picture
            && !out.iter().any(|p| p.url == picture.url)
        {
            out.push(picture);
        }
    };
    add(item.picture.clone());
    let same_page: Vec<_> = sorted.pictures_of(&item.url).collect();
    same_page.into_iter().map(Some).for_each(&mut add);
    if !reference(&item.url) {
        // A large picture of the maker's own, wherever on its site it stands.
        for hit in &sorted.images {
            let page = &hit.first.item;
            if label(&page.url) == label(&item.url) && names(&page.title, &sorted.query) {
                add(hit.first.item.picture.clone());
            }
        }
    }
    add(own.and_then(|d| d.picture.clone()));
    add(told.and_then(|d| d.picture.clone()));
    // Its place is wide, so a tall picture would lose what it shows.
    let tall = |p: &Picture| p.width.zip(p.height).is_some_and(|(w, h)| h > w);
    for (named, only) in [(true, false), (true, true), (false, false), (false, true)] {
        for hit in &sorted.images {
            let page = &hit.first.item;
            let fits = names(&page.title, &sorted.query) == named;
            let picture = page.picture.as_ref().filter(|p| fits && tall(p) == only);
            add(picture.cloned());
        }
    }
    out
}

/// What matters about a thing that is for sale.
fn product(sorted: &Sorted, own: Option<&Detail>, about: &mut About) {
    let shops: Vec<&Hit> = sorted
        .pages
        .iter()
        .copied()
        .filter(|h| is_shop(&h.first.item.url))
        .collect();
    let mut prices: Vec<(f64, Money)> = shops
        .iter()
        .filter_map(|h| {
            h.price().map(|(p, _)| p.clone()).or_else(|| {
                let detail = sorted.details.get(&h.first.item.url)?;
                detail.price.clone()
            })
        })
        .chain(own.and_then(|d| d.price.clone()))
        .filter_map(|m| Some((m.amount.parse().ok()?, m)))
        .collect();
    prices.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut facts = Vec::new();
    if let Some((_, low)) = prices.first() {
        facts.push(("From".to_owned(), price(low)));
    }
    if let Some((tenths, count)) = own.and_then(|d| d.rating) {
        let stars = format!("{}.{} of 5", tenths / 10, tenths % 10);
        facts.push((
            "Rated".to_owned(),
            count.map_or(stars.clone(), |n| format!("{stars}, by {n}")),
        ));
    }
    let mut names: Vec<String> = Vec::new();
    for hit in &shops {
        if let Some(name) = sorted.source(&hit.first.item)
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    if names.len() >= 2 {
        facts.push(("Sold at".to_owned(), format!("{} shops", names.len())));
    }
    facts.append(&mut about.facts);
    facts.truncate(MAX_FACTS);
    about.facts = facts;
}

fn titles<'a>(sorted: &'a Sorted) -> impl Iterator<Item = &'a str> {
    sorted
        .subject
        .hits()
        .iter()
        .map(|h| h.first.item.title.as_str())
}

/// Something to buy that no page of its own was found for: one thing many
/// sell, or a kind of thing to choose from.
fn for_sale(sorted: &Sorted, about: &mut About) {
    about.name = capital(&about.name);
    let goods = sorted.goods();
    // Most often its maker's shop has the most of it.
    let count = |s: &Option<String>| goods.iter().filter(|g| g.source == *s).count();
    let own = goods
        .iter()
        .filter(|g| g.short.is_some() || names(&g.title, &sorted.query))
        .max_by_key(|g| (count(&g.source), g.price.is_some()));
    if let Some(own) = own {
        about.url.clone_from(&own.url);
        about.source.clone_from(&own.source);
        about.icon.clone_from(&own.icon);
        about.pictures.clone_from(&own.pictures);
        about.waiting = own.waiting && own.pictures.is_empty();
        // Not every shop gives its pictures away.
        for other in &goods {
            about.pictures.extend(other.pictures.iter().cloned());
        }
    } else {
        let shows = sorted.images.iter().map(|h| &h.first.item);
        let shows = shows.filter(|i| !is_film(&i.url) && names(&i.title, &sorted.query));
        about.pictures = shows.filter_map(|i| i.picture.clone()).take(4).collect();
    }
    let cost = |m: &&Money| m.amount.parse::<f64>().unwrap_or(f64::MAX);
    let new = |e: &&super::Entry| {
        let worn = |t: &(String, String)| t.0 == "Condition" && t.1 != "New";
        !e.traits.iter().any(worn)
    };
    let prices = || goods.iter().filter(new).filter_map(|g| g.price.as_ref());
    let low = prices().min_by(|a, b| cost(a).total_cmp(&cost(b)));
    let high = prices().max_by(|a, b| cost(a).total_cmp(&cost(b)));
    if let (Some(low), Some(high)) = (low, high) {
        let said = if low.amount == high.amount {
            price(low)
        } else {
            format!("{} to {}", price(low), price(high))
        };
        about.facts.push(("Price".into(), said));
    }
}

/// No page is the thing itself: the search was a question, or a wide subject.
/// The first page that speaks to it answers, under the words searched.
fn answer(sorted: &Sorted, about: &mut About) {
    about.name = capital(&about.name);
    let Some(hit) = sorted
        .pages
        .iter()
        .filter(|h| !is_film(&h.first.item.url))
        .find(|h| h.first.item.text.as_ref().is_some_and(|t| t.len() > 60))
    else {
        about.pictures = sorted
            .images
            .iter()
            .take(3)
            .filter_map(|h| h.first.item.picture.clone())
            .collect();
        return;
    };
    let item = &hit.first.item;
    about.url = Some(item.url.clone());
    about.source = sorted.source(item);
    about.icon = item.site.icon.clone();
    // Under a question stands what answers it, under a name what it is.
    let question = sorted.query.len() >= 5
        || sorted.query.first().is_some_and(|w| {
            matches!(
                w.as_str(),
                "who"
                    | "what"
                    | "when"
                    | "where"
                    | "why"
                    | "how"
                    | "which"
                    | "is"
                    | "are"
                    | "can"
                    | "does"
                    | "do"
                    | "should"
            )
        });
    about.text = item
        .text
        .as_deref()
        .filter(|t| question || defines(t))
        .map(|t| words::brief(&capital(t), 210));
    about.pictures = sorted.pictures_of(&item.url).collect();
    about.pictures.extend(
        sorted
            .details
            .get(&item.url)
            .and_then(|d| d.picture.clone()),
    );
    about.waiting = about.pictures.is_empty() && !sorted.details.answered(&item.url);
}

fn entity_about(sorted: &mut Sorted, entity: &crate::Entity, about: &mut About) {
    about.name.clone_from(&entity.name);
    about.text = entity.text.as_deref().map(|t| words::brief(t, 210));
    about.pictures = entity.picture.iter().cloned().collect();
    about.facts = entity
        .facts
        .iter()
        .filter_map(|f| {
            let value = match &f.value {
                Value::Text(t) => plain(t),
                Value::Number(n) => match &f.unit {
                    Some(unit) => format!("{n} {unit}"),
                    None => n.to_string(),
                },
                Value::Money(m) => price(m),
                Value::Flag(_) | Value::Series { .. } => return None,
            };
            Some((capital(&f.name), value))
        })
        .take(MAX_FACTS)
        .collect();
    if let Some((home, _)) = sorted.subject.official() {
        about.official = true;
        if let Some(site) = crate::catalog::exact(&sorted.subject.request().query)
            .into_iter()
            .find(|s| crate::catalog::agrees(*s, home))
        {
            about.places = site.accounts().collect();
        }
        about.url = Some(home.clone());
        about.source = words::source(home, None);
    }
    about.waiting = false;
    let own: Vec<&Hit> = sorted
        .pages
        .iter()
        .copied()
        .filter(|h| sorted.official(h))
        .collect();
    for hit in own {
        about.id.get_or_insert_with(|| hit.first.item.id.clone());
        about
            .pictures
            .extend(sorted.pictures_of(&hit.first.item.url));
        about.waiting |= about.pictures.is_empty() && !sorted.details.answered(&hit.first.item.url);
        if let Some(d) = sorted.details.get(&hit.first.item.url) {
            about.add_links(d);
            about.pictures.extend(d.picture.clone());
            about.icon.clone_from(&d.icon);
        }
        sorted.taken.insert(hit.first.item.id.clone());
    }
}
