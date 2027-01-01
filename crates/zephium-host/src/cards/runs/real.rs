//! Pages that show themselves only to a browser. A run's own reader comes
//! first and says who it is; where it is turned away or finds nothing, the
//! page is opened as what it is: whole, signed out, out of sight, and gone once
//! it was read. Its site's robots rules hold for it too, a check for robots
//! ends it for that site, and nothing is accepted.
use super::*;
use page_reader::{PagePassage, PageReadout, PageRole};
use std::collections::hash_map::Entry;
use tokio::sync::Semaphore;
use url::Url;
use w::{Found, Passage};
use zephium_core::work::runtime::WorkReadFailure as Wall;
use zephium_engine::workflow::Document;
use zephium_page_assist::consent;
use zephium_product::sites::site_of;
use zephium_public_fetch::{self as fetch, PageRefusal, PublicReader, ReadRefusal, StatusRefusal};
use zephium_workflows::{Browser, Error as FlowError, Reason};

/// Open at once, whoever asks, and for one run.
static OPEN: Semaphore = Semaphore::const_new(3);
pub(super) const FOR_ONE: usize = 2;
/// From one page of a site to the next.
const PACE: Duration = Duration::from_secs(3);
/// How long a site is left alone that turned somebody away.
const SHUT: Duration = Duration::from_secs(10 * 60);
/// Sites one profile keeps in mind.
const MOST: usize = 256;
/// From when a page was asked for until it is taken as far as it came.
const LONGEST: Duration = Duration::from_secs(14);
/// Words enough that the rest of a page is not waited for.
const ENOUGH: usize = 1500;
/// Fewer than these are nothing.
pub(super) const LEAST: usize = 240;
const MOST_WORDS: usize = 96 * 1024;

/// Whether what kept the reader out may let a browser in. A rule against
/// robots, a check for them, a door to sign in at and a plea to come less
/// often are meant for a run whatever it comes with.
pub(super) fn may_open(why: &PageRefusal) -> bool {
    use StatusRefusal as S;
    match why {
        PageRefusal::Empty => true,
        PageRefusal::Robots => false,
        PageRefusal::Read(why) => match why {
            ReadRefusal::Status(why) => {
                matches!(why, S::Denied | S::Client | S::Server | S::Unexpected)
            }
            ReadRefusal::TooLarge(_)
            | ReadRefusal::TooManyRedirects
            | ReadRefusal::Encoding
            | ReadRefusal::Transport
            | ReadRefusal::Timeout(_) => true,
            _ => false,
        },
    }
}

/// Which sites turned a run of this profile away, and when each was last
/// opened.
#[derive(Default)]
pub(in crate::cards) struct Sites(Mutex<HashMap<String, Site>>);

struct Site {
    next: Instant,
    shut: Option<Instant>,
}

impl Sites {
    pub fn is_shut(&self, url: &str) -> bool {
        let Some(site) = site_of(url) else {
            return true;
        };
        self.0.lock().map_or(true, |sites| {
            let shut = sites.get(&site).and_then(|s| s.shut);
            shut.is_some_and(|at| at.elapsed() < SHUT)
        })
    }
    pub fn shut(&self, url: &str) {
        let now = Instant::now();
        if let Some(site) = site_of(url)
            && let Ok(mut sites) = self.0.lock()
        {
            let site = sites.entry(site).or_insert(Site {
                next: now,
                shut: None,
            });
            site.shut = Some(now);
        }
    }
    /// How long to wait before this page, which is then the last of its site.
    fn wait(&self, url: &str) -> Option<Duration> {
        let now = Instant::now();
        let mut sites = self.0.lock().ok()?;
        if sites.len() >= MOST {
            sites.retain(|_, s| s.next > now || s.shut.is_some_and(|at| at.elapsed() < SHUT));
        }
        let full = sites.len() >= MOST;
        let site = match sites.entry(site_of(url)?) {
            Entry::Occupied(site) => site.into_mut(),
            Entry::Vacant(_) if full => return None,
            Entry::Vacant(site) => site.insert(Site {
                next: now,
                shut: None,
            }),
        };
        let at = site.next.max(now);
        site.next = at + PACE;
        Some(at - now)
    }
}

/// What it takes to open one.
pub(super) struct Real<'a> {
    pub engine: &'a Arc<WebviewEngine>,
    /// Signed out and forgotten: the session of the pages a run opens.
    pub partition: Partition,
    pub native: &'a crate::door::Native,
    pub reader: &'a PublicReader,
    pub sites: &'a Sites,
    pub refuses_cookies: bool,
}

impl Real<'_> {
    /// Opens a page, reads it and leaves.
    pub async fn read(
        &self,
        key: Key,
        url: &Url,
        admits: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Found> {
        let _turn = OPEN.acquire().await.map_err(|_| Error::Unavailable)?;
        let wait = self.sites.wait(url.as_str()).ok_or(Error::Unavailable)?;
        tokio::time::sleep(wait).await;
        let admits = |to: &str| admits(to) && !self.sites.is_shut(to);
        if !admits(url.as_str()) {
            return Err(Error::Invalid);
        }
        let page = Browser::open(self.engine.clone(), self.partition, url.as_str())
            .await
            .map_err(|_| Error::Unavailable)?;
        // Nothing is pressed any more on a page that is gone.
        let (_there, there) = watch::channel(true);
        let (mut at, mut best) = (url.clone(), None::<PageReadout>);
        // What it shows comes after its words, so the last look counts.
        let (mut picture, mut shown) = (None, vec![]);
        let (mut presses, mut looks) = (0, 0);
        let began = Instant::now();
        while looks < 8 && began.elapsed() < LONGEST {
            let (doc, whole) = match page.stands().await {
                Ok(Some(stands)) => stands,
                Ok(None) => {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    continue;
                }
                Err(FlowError::Refused(Reason::Challenge)) => {
                    self.sites.shut(url.as_str());
                    return Err(Error::Invalid);
                }
                Err(FlowError::Refused(_)) => return Err(Error::Invalid),
                Err(_) => return Err(Error::Unavailable),
            };
            let here = Url::parse(&doc.url).map_err(|_| Error::Invalid)?;
            if here.origin() != at.origin() || here.path() != at.path() {
                // Where it went on to has rules of its own.
                let until = Instant::now() + Duration::from_secs(4);
                let admits = |to: &Url| admits(to.as_str());
                if !admits(&here) || !fetch::permits(self.reader, &here, until, &admits).await {
                    return Err(Error::Invalid);
                }
                (at, best, picture, shown) = (here, None, None, vec![]);
                continue;
            }
            looks += usize::from(whole);
            if let Some((read, kept)) = self.observe(&doc).await {
                self.passes(&doc.url, &read, kept.observation())?;
                if self.refuses_cookies
                    && presses < 2
                    && let Some(refusal) = pages::plain_refusal(&kept)
                {
                    presses += 1;
                    // The page says next whether it worked.
                    let press = self
                        .native
                        .unseen(key, doc.tab, there.clone(), &kept, refusal);
                    let _ = press.await;
                    continue;
                }
                if consent::walled(kept.observation()) {
                    return Err(Error::Consent);
                }
                let (own, beside) = pictures(kept.observation());
                picture = own.or(picture);
                if beside.len() >= shown.len() {
                    shown = beside;
                }
                let (now, before) = (length(&read), best.as_ref().map_or(0, length));
                let grows = now > before + before / 10;
                if now > before {
                    best = Some(read);
                }
                if whole && !grows && (before.max(now) >= ENOUGH || looks >= 5) {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let read = best.filter(|read| length(read) >= LEAST);
        let read = read.ok_or(Error::Unavailable)?;
        Ok(Found {
            passages: words(&read.passages),
            title: read.title.unwrap_or_default(),
            dated: None,
            picture,
            shown,
        })
    }

    async fn observe(&self, doc: &Document) -> Option<(PageReadout, Arc<page_reader::PageRead>)> {
        let (send, recv) = oneshot::channel();
        self.engine.page_read(doc.tab, doc.epoch, move |r| {
            let _ = send.send(r);
        });
        let read = tokio::time::timeout(Duration::from_secs(8), recv).await;
        let read = read.ok()?.ok()?.ok()?;
        let kept = page_reader::planned_read(doc.tab, read.read)?;
        (read.epoch == doc.epoch && kept.epoch() == read.epoch).then_some((read, kept))
    }

    /// Whether it is the page, and not something that stands before it.
    fn passes(
        &self,
        url: &str,
        read: &PageReadout,
        look: &zephium_agentic::SemanticObservation,
    ) -> Result<()> {
        let title = read.title.as_deref().unwrap_or_default();
        let first = read.passages.iter().take(8).map(|p| p.text.as_str());
        let heading = zephium_agentic::document_wall_heading(look);
        let named = zephium_agentic::WallHeading::classify(title);
        let why = match heading.or(named).map(|h| h.reason()) {
            _ if w::access_challenge(title, &first.collect::<Vec<_>>().join("\n")) => {
                Some(Wall::Challenge)
            }
            why => why,
        };
        match why {
            None | Some(Wall::Consent) => Ok(()),
            Some(Wall::LoginRequired) => Err(Error::Invalid),
            Some(_) => {
                self.sites.shut(url);
                Err(Error::Invalid)
            }
        }
    }
}

/// The picture a page names as its own, and those that stand in it, each with
/// the heading over it.
fn pictures(look: &zephium_agentic::SemanticObservation) -> (Option<String>, Vec<w::Pictured>) {
    use zephium_agentic::SemanticRole as Role;
    /// The one that stands in the head of a page is called by this.
    const ITS_OWN: &str = "Page image";
    const MOST: usize = 24;
    let (mut own, mut all, mut under) = (None, Vec::<w::Pictured>::new(), String::new());
    for node in look.frames().iter().take(1).flat_map(|frame| frame.nodes()) {
        let says = { node.name() }.or(node.text()).map(|text| text.as_str());
        if node.role() == Role::Heading {
            under = says.unwrap_or_default().chars().take(200).collect();
        }
        let Some(url) = { node.image_source() }.filter(|_| node.role() == Role::Image) else {
            continue;
        };
        let url = url.as_url().as_str().to_owned();
        let says = says.unwrap_or_default();
        if says == ITS_OWN {
            own.get_or_insert(url);
        } else if all.len() < MOST
            && !says.trim().is_empty()
            && !fetch::is_mark(says)
            && !fetch::is_mark(&url)
            && !all.iter().any(|shown| shown.url == url)
        {
            let (under, says) = (under.clone(), says.chars().take(200).collect());
            all.push(w::Pictured { under, says, url });
        }
    }
    (own, all)
}

fn length(read: &PageReadout) -> usize {
    let told = read.passages.iter().filter(|p| tells(p));
    told.map(|p| p.text.len()).sum()
}

/// Whether a passage is what a page says, and not a way to somewhere else or
/// something to press.
fn tells(p: &PagePassage) -> bool {
    let figure = || p.text.contains(|c: char| c.is_ascii_digit());
    let says = match p.role {
        PageRole::Link { .. } => p.region == 0 && (p.text.len() >= 16 || figure()),
        PageRole::Button | PageRole::Field(_) | PageRole::Checkbox { .. } | PageRole::Select => {
            false
        }
        _ => true,
    };
    says && p.region < 2 && browser::safe(&p.text)
}

fn words(passages: &[PagePassage]) -> Vec<Passage> {
    let (mut said, mut left) = (HashSet::new(), MOST_WORDS);
    let told = passages.iter().filter(|p| tells(p));
    told.filter(|p| said.insert(p.text.trim()))
        .map_while(|p| {
            left = left.checked_sub(p.text.len())?;
            Some(Passage {
                heading: matches!(p.role, PageRole::Heading(_)),
                text: p.text.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_a_check_and_a_door_are_not_gone_round() {
        use StatusRefusal as S;
        let read = |why| PageRefusal::Read(ReadRefusal::Status(why));
        for shut in [
            PageRefusal::Robots,
            read(S::Challenge),
            read(S::LoginRequired),
            read(S::RateLimited),
            read(S::Missing),
            PageRefusal::Read(ReadRefusal::NotPublicHttps),
            PageRefusal::Read(ReadRefusal::ProxyUnsupported),
        ] {
            assert!(!may_open(&shut), "{shut:?}");
        }
        for open in [PageRefusal::Empty, read(S::Denied), read(S::Server)] {
            assert!(may_open(&open), "{open:?}");
        }
    }

    #[test]
    fn a_site_is_opened_at_a_persons_pace_and_left_once_it_turned_one_away() {
        let sites = Sites::default();
        let (page, part) = ("https://www.example.com/a", "https://pl.example.com/b");
        assert_eq!(sites.wait(page), Some(Duration::ZERO));
        assert!(sites.wait(part).unwrap() > Duration::from_secs(2));
        assert!(sites.wait(page).unwrap() > Duration::from_secs(5));
        assert_eq!(sites.wait("https://example.org/"), Some(Duration::ZERO));
        assert!(!sites.is_shut(page));
        sites.shut(part);
        assert!(sites.is_shut(page) && !sites.is_shut("https://example.org/"));
        assert!(sites.is_shut("not an address"));
    }

    #[test]
    fn a_page_is_told_without_its_ways_out() {
        let passage = |role, text: &str, region| PagePassage {
            id: 1,
            role,
            text: text.into(),
            verbatim: true,
            value: None,
            region,
            href: None,
        };
        let link = PageRole::Link { same_site: true };
        let page = [
            passage(PageRole::Heading(1), "Quiet One", 0),
            passage(link, "Quiet One, black", 0),
            passage(link, "Cart", 0),
            passage(PageRole::Text, "1 299,00 zł", 0),
            passage(PageRole::Text, "1 299,00 zł", 0),
            passage(PageRole::Button, "Add to the cart for 1 299,00 zł", 0),
            passage(PageRole::Text, "All rights reserved", 2),
        ];
        let words = words(&page);
        let told: Vec<_> = words.iter().map(|p| (p.heading, &*p.text)).collect();
        assert_eq!(
            told,
            [
                (true, "Quiet One"),
                (false, "Quiet One, black"),
                (false, "1 299,00 zł")
            ]
        );
    }
}
