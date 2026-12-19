//! The generated file stays in read-only pages. Only matching rows are decoded.
//! Each sorted pair points to a lowercase key and a record in popularity order.
use crate::Part;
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
fn pair(i: usize) -> (&'static str, usize, usize) {
    let pair = &DATA[4 + 8 * i..];
    let ptr = offset(pair);
    (
        string(&mut &block()[ptr & 0x3fff_ffff..]),
        offset(&pair[4..]),
        ptr >> 30,
    )
}

#[derive(Clone, Copy)]
pub struct SiteMatch {
    pub name: &'static str,
    pub kind: &'static str,
    pub address: &'static str,
    pub editions: u16,
    profiles: &'static str,
}
impl SiteMatch {
    fn read(ptr: usize) -> Self {
        let record = &block()[ptr..];
        let mut data = &record[6..];
        Self {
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
    pub fn accounts(self) -> impl Iterator<Item = Part> {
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
            crate::address(&url).then(|| Part {
                name: name.into(),
                url,
            })
        })
    }
}

fn lookup(key: &str, exact: bool) -> Vec<SiteMatch> {
    if key.len() > 256 || key.chars().nth(1).is_none() {
        return vec![];
    }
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
        if !word.starts_with(key) || exact && word != key {
            break;
        }
        let score = (alias == 2, word != key, id);
        if best.len() == 6 && score >= best[5] {
            continue;
        }
        if let Some(at) = best.iter().position(|&(_, _, prior)| prior == id) {
            if best[at] <= score {
                continue;
            }
            best.remove(at);
        }
        best.insert(best.partition_point(|s| *s < score), score);
        best.truncate(6);
    }
    best.into_iter()
        .map(|(_, _, ptr)| SiteMatch::read(ptr))
        .collect()
}
pub fn sites_starting_with(text: &str) -> Vec<SiteMatch> {
    lookup(&text.trim().to_lowercase(), false)
}
pub(crate) fn exact(text: &str) -> Vec<SiteMatch> {
    lookup(&text.trim().to_lowercase(), true)
}
pub(crate) fn strong(text: &str) -> Option<SiteMatch> {
    let key = text.trim().to_lowercase();
    if key.chars().count() < 4 {
        return None;
    }
    let sites = lookup(&key, true);
    let one = sites.first()?;
    if sites.iter().any(|s| s.address != one.address) {
        return None;
    }
    (one.editions >= 12 && one.name.to_lowercase() == key && !one.address.contains('/'))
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
        let (key, ptr, alias) = pair(i);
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
