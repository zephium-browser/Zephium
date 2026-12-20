use crate::{
    destinations::{target_key, Kind},
    doc::{Marks, Role},
    key::PageKey,
    linked::{objects, typed},
    reading::Content,
    results::{site_profile, Profile, ProfileBasis, MAX_SOCIAL},
    Doc,
};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSource {
    Description,
    Lead,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateFact {
    Published,
    Starts,
    Updated,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date(String);
impl Date {
    pub fn parse(raw: &str, which: DateFact, now: u64) -> Option<Self> {
        date(raw, which == DateFact::Starts, now)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decimal(String);
impl Decimal {
    pub fn parse(raw: &str) -> Option<Self> {
        parse_decimal(raw)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Currency(String);
impl Currency {
    pub fn parse(raw: &str) -> Option<Self> {
        parse_currency(raw)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact {
    Price {
        amount: Decimal,
        currency: Currency,
    },
    PriceRange {
        low: Decimal,
        high: Decimal,
        currency: Currency,
    },
    Rating {
        tenths: u8,
        count: Option<u32>,
    },
    Duration {
        seconds: u32,
    },
    Date {
        which: DateFact,
        date: Date,
    },
    Location(String),
    Author(String),
    InStock(bool),
    Version(String),
}
#[derive(Clone)]
pub struct Glance {
    pub title: Option<String>,
    pub site: Option<String>,
    pub text: Option<String>,
    pub text_source: TextSource,
    pub published: Option<Date>,
    pub author: Option<String>,
    pub kind: Option<Kind>,
    pub facts: Vec<Fact>,
    pub picture: Option<Url>,
    pub icon: Option<Box<Url>>,
    pub readable: bool,
    /// The page's own profiles elsewhere, one per network.
    pub social: Vec<Profile>,
}

/// What a video page shows without being read: its still, from the video's
/// own address. Video sites ask cookieless readers to consent first.
pub fn video_still(url: &Url) -> Option<Glance> {
    let host = url
        .host_str()?
        .trim_start_matches("www.")
        .trim_start_matches("m.");
    let path = url.path().trim_matches('/');
    let id = match host {
        "youtube.com" | "youtube-nocookie.com" => match path.split_once('/') {
            None if path == "watch" => url
                .query_pairs()
                .find(|(key, _)| key == "v")
                .map(|(_, value)| value.into_owned())?,
            Some(("shorts" | "embed" | "live", id)) => id.to_owned(),
            _ => return None,
        },
        "youtu.be" => path.to_owned(),
        _ => return None,
    };
    let valid = id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return None;
    }
    Some(Glance {
        title: None,
        site: None,
        text: None,
        text_source: TextSource::Description,
        published: None,
        author: None,
        kind: Some(Kind::Video),
        facts: Vec::new(),
        picture: Url::parse(&format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")).ok(),
        icon: None,
        readable: false,
        social: Vec::new(),
    })
}

impl Glance {
    pub fn has_content(&self) -> bool {
        self.title.is_some()
            || self.text.is_some()
            || self.published.is_some()
            || !self.facts.is_empty()
            || self.picture.is_some()
    }
}

fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

fn valid_time(s: &str) -> bool {
    let Some(s) = s.strip_prefix('T') else {
        return false;
    };
    let clock = if let Some((clock, offset)) = s.split_once(['+', '-']) {
        if offset.len() != 5
            || offset.as_bytes()[2] != b':'
            || digits(&offset[..2]).is_none_or(|n| n >= 24)
            || digits(&offset[3..]).is_none_or(|n| n >= 60)
        {
            return false;
        }
        clock
    } else {
        s.strip_suffix('Z').unwrap_or(s)
    };
    let (clock, fraction) = clock
        .split_once('.')
        .map_or((clock, None), |(c, f)| (c, Some(f)));
    (clock.len() == 5 || clock.len() == 8)
        && clock.as_bytes()[2] == b':'
        && digits(&clock[..2]).is_some_and(|n| n < 24)
        && digits(&clock[3..5]).is_some_and(|n| n < 60)
        && (clock.len() == 5
            || clock.as_bytes()[5] == b':' && digits(&clock[6..8]).is_some_and(|n| n <= 59))
        && fraction.is_none_or(|f| {
            clock.len() == 8 && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn days(year: u32, month: u32, day: u32) -> u32 {
    let year = year - u32::from(month <= 2);
    let month = if month <= 2 { month + 9 } else { month - 3 };
    365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1
}
fn month_days(year: u32, month: u32) -> u32 {
    match month {
        2 => {
            28 + u32::from(
                year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)),
            )
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn date(s: &str, event: bool, now: u64) -> Option<Date> {
    if !s.is_ascii()
        || s.len() < 10
        || s.as_bytes()[4] != b'-'
        || s.as_bytes()[7] != b'-'
        || s.len() > 10 && !valid_time(&s[10..])
    {
        return None;
    }
    let (y, m, d) = (digits(&s[..4])?, digits(&s[5..7])?, digits(&s[8..10])?);
    if y < 1990 || !(1..=12).contains(&m) || !(1..=month_days(y, m)).contains(&d) {
        return None;
    }
    let earliest_year = if event { y - 2 } else { y };
    let ordinal = days(earliest_year, m, d) - days(1970, 1, 1);
    (u64::from(ordinal) <= now / 86400).then(|| Date(s[..10].to_owned()))
}

fn decimal(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(s) => parse_decimal(s),
        Value::Number(n) => parse_decimal(&n.to_string()),
        _ => None,
    }
}
fn parse_decimal(s: &str) -> Option<Decimal> {
    let (whole, frac) = s.split_once('.').map_or((s, None), |(w, f)| (w, Some(f)));
    if whole.len() > 9
        || digits(whole)? >= 1_000_000_000
        || frac.is_some_and(|f| f.len() > 4 || digits(f).is_none())
        || !s.bytes().any(|b| matches!(b, b'1'..=b'9'))
    {
        return None;
    }
    Some(Decimal(s.to_owned()))
}

fn currency(v: &Value) -> Option<Currency> {
    parse_currency(v.as_str()?)
}
fn parse_currency(s: &str) -> Option<Currency> {
    const CODES:&str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BOV BRL BSD BTN BWP BYN BZD CAD CDF CHE CHF CHW CLF CLP CNY COP COU CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MXV MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD USN UYI UYU UYW UZS VED VES VND VUV WST XAF XCD XCG XOF XPF YER ZAR ZMW ZWG";
    (s.len() == 3 && CODES.split_ascii_whitespace().any(|code| code == s))
        .then(|| Currency(s.into()))
}

fn duration(raw: &str) -> Option<u32> {
    let mut s = raw.strip_prefix('P')?;
    let mut total = 0u32;
    if let Some((day, rest)) = s.split_once('D') {
        total = digits(day)?.checked_mul(86400)?;
        s = rest;
    }
    if !s.is_empty() {
        s = s.strip_prefix('T')?;
        if s.is_empty() {
            return None;
        }
        for (unit, multiplier) in [('H', 3600), ('M', 60), ('S', 1)] {
            if let Some((part, rest)) = s.split_once(unit) {
                total = total.checked_add(digits(part)?.checked_mul(multiplier)?)?;
                s = rest;
            }
        }
    }
    (s.is_empty() && (1..=48 * 3600).contains(&total)).then_some(total)
}
fn numeric(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn rating(v: &Value) -> Option<Fact> {
    let value = numeric(&v["ratingValue"])?;
    let best = match v.get("bestRating") {
        None => 5.,
        Some(n) => numeric(n)?,
    };
    if best <= 0. || !(0.0..=best).contains(&value) {
        return None;
    }
    let count = v
        .get("ratingCount")
        .or_else(|| v.get("reviewCount"))
        .and_then(|n| {
            n.as_u64()
                .and_then(|n| n.try_into().ok())
                .or_else(|| digits(n.as_str()?))
        });
    Some(Fact::Rating {
        tenths: (value / best * 50.).round() as u8,
        count,
    })
}
fn price(offer: &Value) -> Option<Fact> {
    let currency = currency(&offer["priceCurrency"])?;
    if let Some(amount) = decimal(&offer["price"]) {
        return Some(Fact::Price { amount, currency });
    }
    let low = decimal(&offer["lowPrice"])?;
    let high = decimal(&offer["highPrice"])?;
    (numeric(&offer["lowPrice"])? <= numeric(&offer["highPrice"])?).then_some(Fact::PriceRange {
        low,
        high,
        currency,
    })
}
fn label(v: &Value) -> Option<String> {
    crate::shown(v.as_str().or_else(|| v["name"].as_str())?, 80)
}

fn linked_picture(field: &Value, page: &Url) -> Option<Url> {
    let items = field
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(field));
    for item in items {
        for raw in [
            item.as_str(),
            item["url"].as_str(),
            item["contentUrl"].as_str(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        {
            if raw.is_empty()
                || raw.len() > crate::key::MAX_URL_BYTES
                || raw.chars().any(char::is_control)
            {
                continue;
            }
            if let Ok(url) = page.join(raw)
                && target_key(&url).is_some()
            {
                return Some(url);
            }
        }
    }
    None
}

impl Glance {
    pub(crate) fn into_cached_preview(mut self) -> Option<Self> {
        if self.text.as_deref().is_some_and(is_glance_boilerplate) {
            return None;
        }
        self.facts.retain(|fact| match fact {
            Fact::Date {
                which: DateFact::Published | DateFact::Updated,
                date,
            } => {
                if self.published.as_ref().is_none_or(|shown| shown < date) {
                    self.published = Some(date.clone());
                }
                false
            }
            _ => true,
        });
        Some(self)
    }

    fn add(&mut self, fact: Option<Fact>) {
        if let Some(fact) = fact
            && self.facts.len() < 6
            && !self.facts.contains(&fact)
        {
            self.facts.push(fact);
        }
    }

    fn object(&mut self, v: &Value, page: &Url, now: u64) {
        let article = ["Article", "NewsArticle", "BlogPosting"]
            .iter()
            .any(|t| typed(v, t));
        let video = typed(v, "VideoObject");
        let product = typed(v, "Product");
        let software = typed(v, "SoftwareApplication");
        let recipe = typed(v, "Recipe");
        let event = typed(v, "Event");
        let place = typed(v, "LocalBusiness") || typed(v, "Place");
        let book = typed(v, "Book");
        if self.picture.is_none() {
            self.picture = ["image", "thumbnailUrl"]
                .iter()
                .find_map(|&field| linked_picture(&v[field], page));
        }
        let webpage = typed(v, "WebPage");
        if !(article || video || product || software || recipe || event || place || book || webpage)
        {
            return;
        }
        let mut priced = false;
        if product || software {
            let offers = &v["offers"];
            for offer in offers
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(offers))
            {
                let fact = price(offer);
                priced = fact.is_some();
                self.add(fact);
                let stock = match offer["availability"]
                    .as_str()
                    .and_then(|s| s.rsplit('/').next())
                {
                    Some("InStock") => Some(true),
                    Some("OutOfStock" | "SoldOut") => Some(false),
                    _ => None,
                };
                self.add(stock.map(Fact::InStock));
                if priced {
                    break;
                }
            }
        }
        if product || recipe || software || place {
            self.add(rating(&v["aggregateRating"]));
        }
        if video || recipe {
            let field = if video { "duration" } else { "totalTime" };
            self.add(
                v[field]
                    .as_str()
                    .and_then(duration)
                    .map(|seconds| Fact::Duration { seconds }),
            );
        }
        if article || book || recipe {
            let v = &v["author"];
            let author = label(v.as_array().and_then(|a| a.first()).unwrap_or(v));
            if self.author.is_none() {
                self.author = author.clone();
            }
            self.add(author.map(Fact::Author));
        }
        if article || video || recipe || book || product || webpage {
            for field in ["datePublished", "dateModified"] {
                if let Some(day) = v[field].as_str().and_then(|s| date(s, false, now)) {
                    self.published = self.published.take().max(Some(day));
                }
            }
        }
        if event {
            self.add(
                v["startDate"]
                    .as_str()
                    .and_then(|s| date(s, true, now))
                    .map(|date| Fact::Date {
                        which: DateFact::Starts,
                        date,
                    }),
            );
            self.add(label(&v["location"]).map(Fact::Location));
        }
        if place {
            self.add(label(&v["address"]["addressLocality"]).map(Fact::Location));
        }
        if software {
            self.add(label(&v["softwareVersion"]).map(Fact::Version));
        }
        let kind = if software {
            Some(Kind::Software)
        } else if product && priced {
            Some(Kind::Product)
        } else if recipe {
            Some(Kind::Recipe)
        } else if event {
            Some(Kind::Event)
        } else if place {
            Some(Kind::Place)
        } else if video {
            Some(Kind::Video)
        } else if article {
            Some(Kind::Article)
        } else {
            None
        };
        self.kind = self.kind.or(kind);
    }
}

pub fn is_glance_boilerplate(text: &str) -> bool {
    crate::reading::boilerplate(text) || boilerplate(text)
}

fn boilerplate(text: &str) -> bool {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    [
        "reader-supported",
        "reader supported",
        "reader‑supported",
        "affiliate links",
        "affiliate commission",
        "we may earn a commission",
        "we may receive compensation",
        "we may receive a commission",
        "earn from qualifying purchases",
        "we independently evaluate all",
        "when you purchase through links",
        "this website uses cookies",
        "subscribe to our newsletter",
        "sign up for our newsletter",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
        || lower.starts_with("last updated")
        || lower.starts_with("updated on ")
        || lower.starts_with("written by ")
        || lower.starts_with("by ") && {
            let mut names = text[3..]
                .split([',', '|', '•', '–'])
                .next()
                .unwrap_or("")
                .split_whitespace();
            names
                .next()
                .is_some_and(|s| s.starts_with(char::is_uppercase))
                && names
                    .next()
                    .is_some_and(|s| s.starts_with(char::is_uppercase))
                && names.count() <= 4
        }
}

pub fn glance(doc: &Doc) -> Glance {
    glance_at(doc, unix_now())
}
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

/// A lead without the pronunciation an encyclopedia puts after a name.
fn unspoken(text: &str) -> String {
    const SOUNDS: &[char] = &[
        'ˈ', 'ˌ', 'ə', 'ɪ', 'ɛ', 'ʊ', 'ʃ', 'ʒ', 'θ', 'ð', 'ŋ', 'ɑ', 'ɔ', 'æ', 'ː',
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|at| open + at) else {
            break;
        };
        out.push_str(&rest[..open]);
        if !rest[open..close].contains(SOUNDS) {
            out.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    let spoken = out.split_whitespace().collect::<Vec<_>>().join(" ");
    spoken.replace(" ,", ",").replace(" .", ".")
}

/// Titles a bot check or wall puts in front of the page it guards.
const CHECK_TITLES: &[&str] = &[
    "just a moment",
    "attention required",
    "access denied",
    "security check",
    "one moment, please",
    "please wait",
    "verifying you are human",
    "are you a robot",
];

fn checked(title: &str) -> bool {
    let title = title
        .trim()
        .trim_end_matches(['.', '…', '!'])
        .to_lowercase();
    let title = title
        .split([' ', '|', '-', '–'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    CHECK_TITLES.iter().any(|check| {
        title == *check
            || title
                .strip_prefix(check)
                .is_some_and(|rest| rest.starts_with(' '))
    })
}

/// The profiles a page names as its own: its organisation's `sameAs`, then
/// links to a known network's profile in its header and footer, then in its
/// body; one per network, at most `MAX_SOCIAL`.
fn profiles(doc: &Doc, content: &Content) -> Vec<Profile> {
    let mut out: Vec<Profile> = Vec::new();
    let mut add = |url: &Url, basis: ProfileBasis| {
        if out.len() >= MAX_SOCIAL || url.scheme() != "https" {
            return;
        }
        let Some(network) = site_profile(url) else {
            return;
        };
        if out.iter().any(|held| held.network == network) || PageKey::from_url(url).is_err() {
            return;
        }
        out.push(Profile {
            basis,
            network,
            url: url.clone(),
        });
    };
    objects(doc.head(), |object| {
        if !typed(object, "Organization") {
            return;
        }
        let links = &object["sameAs"];
        for link in links
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(links))
            .iter()
            .filter_map(Value::as_str)
        {
            if let Ok(url) = Url::parse(link) {
                add(&url, ProfileBasis::SameAs);
            }
        }
    });
    let body: std::collections::BTreeSet<usize> = content.iter(doc).map(|(at, _)| at).collect();
    let links = || {
        doc.nodes()
            .iter()
            .enumerate()
            .filter(|(_, node)| node.role == Role::Link && !node.hidden)
            .filter_map(|(at, node)| Some((at, node.destination.as_ref()?)))
    };
    for (_, url) in links().filter(|(at, _)| !body.contains(at)) {
        add(url, ProfileBasis::Navigation);
    }
    for (_, url) in links().filter(|(at, _)| body.contains(at)) {
        add(url, ProfileBasis::Navigation);
    }
    out
}

pub fn glance_at(doc: &Doc, now: u64) -> Glance {
    from_content(doc, now, &Content::new(doc))
}
pub(crate) fn from_content(doc: &Doc, now: u64, content: &Content) -> Glance {
    summarize(doc, now, content, false)
}

/// For a search hit, keep a single product's name, photo and offer together.
/// An organisation logo earlier in the document is not a product photo.
pub fn result(doc: &Doc) -> Glance {
    summarize(doc, unix_now(), &Content::new(doc), true)
}

fn summarize(doc: &Doc, now: u64, content: &Content, result: bool) -> Glance {
    let head = doc.head();
    let walled = crate::site::challenge(doc) || checked(&head.title);
    let mut short_lead = None;
    let lead = content.iter(doc).find_map(|(_, n)| {
        if n.role != Role::Paragraph || n.marks.has(Marks::BYLINE) || boilerplate(&n.text) {
            return None;
        }
        if n.text.chars().nth(79).is_some() {
            return crate::shown(&n.text, 300);
        }
        if short_lead.is_none() && n.text.ends_with(['.', '!', '?', '。', '！', '？']) {
            short_lead = crate::shown(&n.text, 300);
        }
        None
    });
    let mut text_source = TextSource::Lead;
    let text = lead
        .map(|text| unspoken(&text))
        .or_else(|| {
            let text = head
                .description
                .as_deref()
                .filter(|s| !is_glance_boilerplate(s))
                .and_then(|s| crate::shown(s, 300))?;
            text_source = TextSource::Description;
            Some(text)
        })
        .or(short_lead);
    let mut glance = Glance {
        title: crate::shown(&head.title, 300).or_else(|| {
            content.iter(doc).find_map(|(_, n)| {
                matches!(n.role, Role::Heading { level: Some(1) })
                    .then(|| crate::shown(&n.text, 300))
                    .flatten()
            })
        }),
        site: crate::shown(&head.site_name, 300),
        text,
        text_source,
        published: [&head.published, &head.modified]
            .into_iter()
            .filter_map(|v| date(v.as_deref()?, false, now))
            .max(),
        author: None,
        kind: None,
        facts: Vec::new(),
        icon: head
            .icon
            .as_ref()
            .filter(|url| target_key(url).is_some())
            .cloned()
            .map(Box::new),
        picture: head
            .image
            .as_ref()
            .filter(|u| head.social_image && target_key(u).is_some())
            .cloned(),
        readable: content.chars >= 600 && !walled,
        social: profiles(doc, content),
    };
    // A check or a wall speaks for the page in front of it: none of its words or pictures are the page's.
    if walled {
        glance.title = None;
        glance.text = None;
        glance.picture = None;
        glance.social.clear();
        return glance;
    }
    let mut products = 0;
    let mut product = None;
    objects(head, |obj| {
        if result && typed(obj, "Product") {
            products += 1;
            if products == 1 {
                let mut item = glance.clone();
                item.facts.clear();
                item.picture = None;
                item.title = obj["name"]
                    .as_str()
                    .and_then(|name| crate::shown(name, 300))
                    .or(item.title);
                item.object(obj, doc.page(), now);
                product = Some(item);
            }
        }
        glance.object(obj, doc.page(), now);
    });
    if products == 1
        && let Some(item) = product
    {
        glance.title = item.title;
        glance.facts = item.facts;
        glance.picture = item
            .picture
            .or_else(|| head.image.clone().filter(|url| target_key(url).is_some()));
    } else if products > 1 {
        // A listing does not establish a price or a rating for one model.
        glance.facts.retain(|f| {
            !matches!(
                f,
                Fact::Price { .. }
                    | Fact::PriceRange { .. }
                    | Fact::Rating { .. }
                    | Fact::InStock(_)
            )
        });
        glance.picture = head.image.clone().filter(|url| target_key(url).is_some());
    }
    if glance.picture.is_none() {
        glance.picture = content
            .iter(doc)
            .filter(|(_, n)| n.marks.has(Marks::LARGE_IMAGE))
            .filter_map(|(_, n)| n.image_source.as_ref())
            .find(|url| target_key(url).is_some())
            .cloned();
    }
    if glance.kind.is_none() {
        glance.kind = if head.video {
            Some(Kind::Video)
        } else if head
            .kind
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("article"))
        {
            Some(Kind::Article)
        } else {
            None
        };
    }
    glance
}
