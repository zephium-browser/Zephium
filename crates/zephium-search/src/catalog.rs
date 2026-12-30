//! The generated file stays in read-only pages. Only matching rows are decoded.
//! Each sorted pair points to a lowercase key and a record in popularity order.
use crate::Jump;
use url::Url;

static DATA: &[u8] = include_bytes!("../catalog/sites.bin");
fn offset(data: &[u8]) -> usize {
    u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize
}
fn block() -> &'static [u8] {
    &DATA[4 + 8 * offset(DATA)..]
}
fn string(data: &mut &'static [u8]) -> &'static str {
    let (text, rest) = data.split_at(
        data.iter()
            .position(|&b| b == 0)
            .expect("catalog terminator"),
    );
    *data = &rest[1..];
    std::str::from_utf8(text).expect("catalog text")
}
// The key ends at the first zero. Compare only the bytes the user typed,
// even when thousands of longer names share a prefix like "uni".
fn pair(i: usize) -> (&'static [u8], usize, usize) {
    let pair = &DATA[4 + 8 * i..];
    let ptr = offset(pair);
    (&block()[ptr & 0x3fff_ffff..], offset(&pair[4..]), ptr >> 30)
}

#[derive(Clone, Copy)]
pub struct SiteMatch {
    pub name: &'static str,
    pub kind: &'static str,
    pub address: &'static str,
    pub editions: u16,
    priority: u8,
    profiles: &'static str,
}
impl SiteMatch {
    fn read(ptr: usize) -> Self {
        let record = &block()[ptr..];
        let mut data = &record[10..];
        Self {
            priority: record[6],
            kind: string(&mut &block()[offset(record)..]),
            editions: u16::from_le_bytes([record[4], record[5]]),
            name: string(&mut data),
            address: string(&mut data),
            profiles: string(&mut data),
        }
    }
    pub fn url(self) -> Option<Url> {
        let url = Url::parse(&format!("https://{}", self.address)).ok()?;
        crate::address(&url).then_some(url)
    }
    pub fn accounts(self) -> impl Iterator<Item = Jump> {
        self.profiles.split_ascii_whitespace().filter_map(|s| {
            let (code, handle) = s.split_at(1);
            let (name, base) = match code {
                "g" => ("GitHub", "github.com/"),
                "y" => ("YouTube", "www.youtube.com/channel/"),
                "x" => ("X", "x.com/"),
                "i" => ("Instagram", "www.instagram.com/"),
                "l" => ("LinkedIn", "www.linkedin.com/company/"),
                "d" => ("Discord", "discord.gg/"),
                "r" => ("Reddit", "www.reddit.com/r/"),
                _ => return None,
            };
            let url = Url::parse(&format!("https://{base}{handle}")).ok()?;
            crate::address(&url).then(|| Jump {
                note: None,
                id: format!("own-{code}"),
                name: name.into(),
                at: Some(url.clone()),
                url,
            })
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Locale {
    country: Option<usize>,
    polish: bool,
    german: bool,
}

const COUNTRIES: [&str; 8] = ["pl", "de", "gb", "us", "fr", "es", "it", "ua"];

impl Locale {
    pub fn system() -> Self {
        let locale = sys_locale::get_locale().unwrap_or_default();
        let country = crate::Person::lives_in();
        let language = locale.split(['-', '_']).next().unwrap_or_default();
        Self::parse(&country.map_or(locale.clone(), |country| format!("{language}-{country}")))
    }
    pub fn parse(tag: &str) -> Self {
        let mut parts = tag.split(['-', '_']);
        let lang = parts.next().unwrap_or_default();
        let region = parts.find(|s| s.len() == 2).unwrap_or_default();
        Self {
            country: COUNTRIES
                .iter()
                .position(|c| c.eq_ignore_ascii_case(region)),
            polish: lang.eq_ignore_ascii_case("pl"),
            german: lang.eq_ignore_ascii_case("de"),
        }
    }

    fn localize(self, mut site: SiteMatch) -> SiteMatch {
        if self.polish {
            match site.address {
                "www.uw.edu.pl" => site.name = "Uniwersytet Warszawski",
                "www.uj.edu.pl" => site.name = "Uniwersytet Jagielloński",
                _ => {}
            }
            site.kind = match site.kind {
                "Polish online marketplace" => "Platforma zakupowa",
                "Polish web portal" => "Portal internetowy",
                "Polish retail bank" => "Bank detaliczny",
                "Parcel delivery service" => "Przesyłki kurierskie",
                "Polish railways" => "Polskie Koleje Państwowe",
                "Polish public university" => "Uniwersytet publiczny",
                "Polish mobile network" => "Sieć komórkowa",
                "Web browser" => "Przeglądarka internetowa",
                "Video sharing platform" => "Serwis wideo",
                "Multilingual online encyclopedia" => "Encyklopedia internetowa",
                other => other,
            };
        } else if self.german {
            site.kind = match site.kind {
                "Rail travel" => "Bahnreisen",
                "Savings banks" => "Sparkassen",
                "Online department store" => "Online-Kaufhaus",
                "Video sharing platform" => "Videoplattform",
                "Multilingual online encyclopedia" => "Online-Enzyklopädie",
                other => other,
            };
        }
        site
    }
}

/// Where a site of this name is at home, if only one has it.
pub(crate) fn home(name: &str) -> Option<Url> {
    // Names an engine has for them, which are not their own, or which more
    // than one goes by.
    let known = match &*crate::words::joined(name) {
        "x" => "x.com",
        "hbomax" | "max" => "www.hbomax.com",
        "appletv" | "itunes" => "tv.apple.com",
        "primevideo" | "amazonprimevideo" | "amazonvideo" => "www.primevideo.com",
        "disneyplus" => "www.disneyplus.com",
        "skyshowtime" => "www.skyshowtime.com",
        "canal" | "canalplus" => "www.canalplus.com",
        "googleplaymoviestv" | "googleplay" => "play.google.com",
        "playstationstore" | "playstation" | "psstore" => "store.playstation.com",
        "epicgamesstore" | "epicgames" => "store.epicgames.com",
        "nintendo" | "nintendoeshop" | "nintendostore" => "www.nintendo.com",
        "steam" => "store.steampowered.com",
        "tidal" => "tidal.com",
        "crunchyroll" => "www.crunchyroll.com",
        _ => "",
    };
    if !known.is_empty() {
        return Url::parse(&format!("https://{known}/")).ok();
    }
    match exact(name)[..] {
        [site] => site.url(),
        _ => None,
    }
}

// Scores do not depend on the length of the prefix. Typing another letter
// narrows the same order. Only an exact name can promote a new destination.
fn lookup(key: &str, locale: Option<Locale>) -> Vec<SiteMatch> {
    if key.len() > 256 || key.contains('\0') || key.chars().nth(1).is_none() {
        return vec![];
    }
    let minimum = if key.chars().count() < 5 { 75 } else { 52 };
    let key = key.as_bytes();
    let count = offset(DATA);
    let mut lo = 0;
    let mut hi = count;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if pair(mid).0 < key {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    let mut best = Vec::with_capacity(7);
    for i in lo..count {
        let (word, id, alias) = pair(i);
        let Some(rest) = word.strip_prefix(key) else {
            break;
        };
        let exact = rest.first() == Some(&0);
        if locale.is_none() && !exact {
            break;
        }
        let record = &block()[id..];
        let base = i16::from(record[6] & 127);
        let exact_name = exact && alias == 0;
        let mut score = base + if record[6] & 128 != 0 { 12 } else { 0 };
        if let Some(locale) = locale {
            if base == 0 && !exact_name || base == 1 {
                continue;
            }
            let regional = u16::from_le_bytes([record[7], record[8]]);
            if let Some(country) = locale.country {
                let rank = (regional >> (country * 2)) & 3;
                score += [0, 5, 13, 23][usize::from(rank)];
                if usize::from(record[9]) == country + 1 && base >= 40 {
                    score += 21;
                }
            }
            if alias == 2 && !exact {
                if !locale.country.is_some_and(|c| {
                    (regional >> (c * 2)) & 3 > 0 || usize::from(record[9]) == c + 1
                }) {
                    continue;
                }
                score -= 12;
            }
            if exact_name && (base == 0 || base >= 15) {
                score = score.max(64);
            }
            if score < minimum && !exact_name || score < 45 {
                continue;
            }
        }
        let order = (std::cmp::Reverse(score), !exact_name, id);
        if best.len() == 6 && order >= best[5] {
            continue;
        }
        if let Some(at) = best.iter().position(|&(_, _, prior)| prior == id) {
            if best[at] <= order {
                continue;
            }
            best.remove(at);
        }
        best.insert(best.partition_point(|s| *s < order), order);
        best.truncate(6);
    }
    if locale.is_some()
        && let Some(&(top, prefix, _)) = best.first()
    {
        best.retain(|(score, partial, id)| {
            let namesake = !prefix && !partial && (block()[*id + 6] == 0 || top.0 - score.0 <= 32);
            namesake
                || *score == top
                || score.0 >= 75 && (!partial && block()[*id + 6] >= 75 || top.0 - score.0 <= 6)
        });
        best.truncate(2);
    }
    best.into_iter()
        .map(|(_, _, ptr)| {
            let site = SiteMatch::read(ptr);
            locale.map_or(site, |l| l.localize(site))
        })
        .collect()
}
pub fn sites_starting_with(text: &str) -> Vec<SiteMatch> {
    starting(text, Locale::system())
}
pub(crate) fn starting(text: &str, locale: Locale) -> Vec<SiteMatch> {
    lookup(&text.trim().to_lowercase(), Some(locale))
}
pub(crate) fn exact(text: &str) -> Vec<SiteMatch> {
    lookup(&text.trim().to_lowercase(), None)
}
pub(crate) fn strong(text: &str) -> Option<SiteMatch> {
    let key = text.trim().to_lowercase();
    let sites = lookup(&key, None);
    if let Some(primary) = sites
        .iter()
        .find(|s| s.priority & 128 != 0 && s.name.to_lowercase() == key)
    {
        return Some(*primary);
    }
    let one = sites.first()?;
    (key.chars().count() >= 4
        && one.priority >= 60
        && one.editions >= 12
        && one.name.to_lowercase() == key
        && !one.address.contains('/')
        && sites.iter().all(|s| s.address == one.address))
    .then_some(*one)
}
pub(crate) fn agrees(site: SiteMatch, url: &Url) -> bool {
    site.url().is_some_and(|home| {
        crate::matches_site(url, &home)
            && home.path().trim_end_matches('/') == url.path().trim_end_matches('/')
    })
}

/// A weak alias can confirm a matching address, but cannot veto an independently
/// evidenced namesake (e.g. ACME is also an abbreviation for a supermarket).
pub(crate) fn compatible(sites: &[SiteMatch], query: &str, url: &Url) -> bool {
    sites
        .iter()
        .all(|s| s.editions < 10 && !s.name.eq_ignore_ascii_case(query))
        || sites.iter().any(|s| agrees(*s, url))
}

#[test]
fn shipped_index_decodes_to_public_addresses() {
    for i in 0..offset(DATA) {
        let (mut bytes, ptr, alias) = pair(i);
        let key = string(&mut bytes);
        let site = SiteMatch::read(ptr);
        assert!(site.url().is_some(), "invalid entry {i}");
        if alias == 0 {
            assert_eq!(site.name.to_lowercase(), key);
            assert_eq!(
                site.accounts().count(),
                site.profiles.split_ascii_whitespace().count()
            );
        }
    }
}
