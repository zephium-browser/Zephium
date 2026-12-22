//! What stands for each thing that was found: its values, put into the parts
//! any answer is made of.

use super::place::{Below, Beside};
use super::*;
use url::Url;
use zephium_host::cards::runs::regional;
use zephium_search::{Clip, Jump, Page};
use zephium_ui::parts::found::{
    ClipRow, Fact, Facts, Foot, Head, Mark, PageCard, PageRow, Scale, Shelf, Short, Still, Told,
    Way, Whose,
};
use zephium_ui::sign::Sign;

/// The least width of a mark that stands beside a name.
const OWN: i32 = 56;

impl SearchLayer {
    pub(super) fn wall(&self) -> Option<&'static str> {
        use zephium_search::Wall;
        let State::Failed(Error::Wall(wall)) = self.now.as_ref()?.state else {
            return None;
        };
        Some(match wall {
            Wall::Challenge => "Your search engine needs to check that you’re human.",
            Wall::Consent => "Your search engine needs your consent before showing results.",
            Wall::LoginRequired => "Your search engine asks you to sign in.",
            Wall::Denied => "Your search engine blocked this search.",
            Wall::Unreadable => "Zephium couldn’t read the results. You can open them directly.",
            Wall::NoResults => return None,
        })
    }

    /// What a search says of itself while there is nothing to see.
    fn state(&self) -> &'static str {
        let Some(now) = &self.now else { return "" };
        if let Some(wall) = self.wall() {
            return wall;
        }
        match now.state {
            _ if now.shown.is_some() => "",
            State::Queued => "Waiting for another search to finish…",
            State::Slow => "This takes longer than usual…",
            State::Looking => "Looking…",
            _ if now.found() => "Looking…",
            State::Failed(Error::Offline) => "You’re offline. Connect and search again.",
            State::Failed(Error::Invalid) => "These words can’t be searched. Try fewer.",
            State::Failed(_) => "The search didn’t go through.",
            State::Done => "Nothing found for these words. Try fewer, or other ones.",
        }
    }

    /// Everything it found is there to be seen.
    pub(super) fn sheet(&self) -> Option<&Arc<Sheet>> {
        let now = self.now.as_ref()?;
        now.shown.map(|_| &now.row.sheet)
    }

    pub(super) fn head(&self, shelf: Shelf, scale: Scale) -> Option<Head> {
        let now = self.now.as_ref()?;
        let state = self.state().into();
        let Some(sheet) = self.sheet() else {
            return Some(Head {
                name: now.row.name(),
                grand: false,
                icon: None,
                about: SharedString::default(),
                words: SharedString::default(),
                said: None,
                sign: None,
                meanings: Vec::new(),
                state,
                time: now.row.time(),
                wide: self.breadth.whole,
                shelf,
                scale,
            });
        };
        let (said, meanings, note) = match &sheet.said {
            Some(said) => (
                (!said.said.is_empty())
                    .then(|| (said.asked.clone().into(), said.said.clone().into())),
                said.meanings.iter().map(|m| m.clone().into()).collect(),
                said.note.clone(),
            ),
            None => (None, Vec::new(), String::new()),
        };
        // Beside a page only the name stays over the list.
        let about = sheet.about.clone().filter(|a| !a.is_empty());
        let about = about.filter(|_| !sheet.thing || !self.is_beside());
        let words = sheet.words.clone();
        let apart = self.is_told(sheet) || self.told(scale).is_some();
        let words = words.filter(|_| sheet.thing && !apart);
        Some(Head {
            name: now.row.name(),
            grand: sheet.thing,
            icon: self.own_icon(sheet),
            about: about.unwrap_or(note).into(),
            words: words.unwrap_or_default().into(),
            said,
            sign: self.sky(),
            meanings,
            state,
            time: now.row.time(),
            wide: self.breadth.whole,
            shelf,
            scale,
        })
    }

    /// The mark of the place that was searched for stands before its name.
    fn own_icon(&self, sheet: &Sheet) -> Option<Arc<RenderImage>> {
        let page = sheet
            .pages
            .first()
            .filter(|_| sheet.official && sheet.thing)?;
        let home = sheet
            .home
            .as_ref()
            .and_then(|home| self.site_icon(home, None));
        let icon = home.or_else(|| self.site_icon(&page.url, page.icon.as_ref()));
        // One made for a line of text would only be blown up beside a name.
        icon.filter(|icon| icon.size(0).width.0 >= OWN)
    }

    pub(super) fn marks(&self, scale: Scale) -> Vec<Mark> {
        let figures = self.sheet().map_or(&[][..], |sheet| &sheet.figures);
        let mark = |figure: &zephium_search::Figure| Mark {
            value: regional(&figure.value).into(),
            note: figure.note.clone().into(),
            whose: Whose {
                name: figure.note.clone().into(),
                icon: figure.of.as_ref().and_then(|url| self.site_icon(url, None)),
            },
            scale,
        };
        figures.iter().map(mark).collect()
    }

    /// The way to its own page, by its address.
    pub(super) fn own_way(&self, sheet: &Sheet, shelf: Shelf, scale: Scale) -> Option<Way> {
        let page = sheet.pages.first().filter(|_| sheet.official)?;
        let home = page.at.as_ref().or(sheet.home.as_ref());
        let host = home.and_then(Url::host_str);
        let name = host.map_or(&*page.site, |host| host.trim_start_matches("www."));
        Some(Way {
            name: name.to_owned().into(),
            note: SharedString::default(),
            icon: match self.own_icon(sheet) {
                Some(_) => None,
                None => self.site_icon(&page.url, page.icon.as_ref()),
            },
            main: true,
            shelf,
            scale,
        })
    }

    pub(super) fn way(&self, jump: &Jump, shelf: Shelf, scale: Scale) -> Way {
        Way {
            name: jump.name.clone().into(),
            note: regional(jump.note.as_deref().unwrap_or_default()).into(),
            // Another site is known by its mark, a part of this one by its name.
            icon: jump.at.as_ref().and_then(|at| self.site_icon(at, None)),
            main: false,
            shelf,
            scale,
        }
    }

    /// A page around a thing, by what it is good for.
    pub(super) fn page_card(
        &self,
        page: &Page,
        icon: Option<Arc<RenderImage>>,
        shelf: Shelf,
        scale: Scale,
    ) -> PageCard {
        let good = &page.good;
        PageCard {
            title: regional(&good.title).into(),
            note: regional(&good.note).into(),
            whose: Whose {
                name: page.site.clone().into(),
                icon,
            },
            words: good.words.clone().unwrap_or_default().into(),
            price: SharedString::default(),
            // One that does not come leaves its place to the words.
            picture: match page.picture.as_ref() {
                Some(p) if self.reads.awaits(&p.url) => self.picture(Some(p)),
                _ => Still::None,
            },
            wide: 0.,
            high: None,
            shelf,
            scale,
        }
    }

    pub(super) fn voice_row(voice: &Page, shelf: Shelf, scale: Scale) -> ClipRow {
        let place = match &voice.by {
            Some(by) if !by.is_empty() => format!("{}, {by}", voice.site),
            _ => voice.site.clone(),
        };
        let when = voice.when.iter().map(String::as_str);
        let by: Vec<&str> = std::iter::once(&*place).chain(when).collect();
        ClipRow {
            title: voice.title.clone().into(),
            by: by.join("  ·  ").into(),
            length: SharedString::default(),
            picture: Still::None,
            wide: 0.,
            shelf,
            scale,
        }
    }

    /// What a thing is, where it stands under its pictures or its pages.
    pub(super) fn told(&self, scale: Scale) -> Option<Told> {
        let sheet = self.sheet().filter(|sheet| sheet.thing)?;
        let under = self.is_beside() || !self.laid.band.is_empty();
        let words = sheet
            .words
            .clone()
            .filter(|_| under && !self.is_told(sheet))?;
        Some(Told {
            words: words.into(),
            whose: None,
            wide: match self.is_beside() {
                true => zephium_canvas::model::search::SLIM,
                false => self.breadth.list,
            },
            shelf: Shelf::default(),
            scale,
        })
    }

    /// The page at `i` tells what the thing is, instead of standing among the
    /// others.
    pub(super) fn tells(&self, sheet: &Sheet, i: usize) -> bool {
        self.is_told(sheet) && i == usize::from(sheet.official)
    }

    fn is_told(&self, sheet: &Sheet) -> bool {
        sheet.thing && sheet.tells && !self.is_beside()
    }

    /// The same as the page that says it.
    pub(super) fn teller(
        &self,
        page: &Page,
        icon: Option<Arc<RenderImage>>,
        shelf: Shelf,
        scale: Scale,
    ) -> Told {
        let words = self.sheet().and_then(|sheet| sheet.words.clone());
        Told {
            words: words.unwrap_or_default().into(),
            whose: Some(Whose {
                name: page.site.clone().into(),
                icon,
            }),
            wide: self.breadth.list,
            shelf,
            scale,
        }
    }

    pub(super) fn facts(&self, scale: Scale) -> Option<Facts> {
        let sheet = self.sheet()?;
        let facts = &sheet.facts;
        (!facts.is_empty()).then(|| Facts {
            rows: self.is_beside() || self.is_told(sheet) || self.told(scale).is_some(),
            facts: facts
                .iter()
                .map(|(name, value)| Fact {
                    name: name.clone().into(),
                    value: regional(value).into(),
                    page: None,
                })
                .collect(),
            open: None,
            scale,
        })
    }

    pub(super) fn foot(&self, below: Below, shelf: Shelf, scale: Scale) -> Foot {
        let sheet = self.sheet();
        let answered = sheet.is_some_and(|s| s.first_pages() == 0 && !s.pages.is_empty());
        let mut mark = None;
        let (words, sign) = match below {
            Below::More(1) if answered => ("1 page".to_owned(), Some(Sign::Down)),
            Below::More(n) if answered => (format!("{n} pages"), Some(Sign::Down)),
            Below::More(n) => (format!("{n} more"), Some(Sign::Down)),
            Below::Fewer => ("Fewer".to_owned(), Some(Sign::Up)),
            Below::Again => ("Try again".to_owned(), Some(Sign::Reload)),
            Below::Deeper => ("Look deeper".to_owned(), Some(Sign::Search)),
            Below::Engine => {
                let engine = self.subject().and_then(|s| s.engine());
                mark = self
                    .engine_page()
                    .and_then(|page| self.site_icon(&page, None));
                let name = engine.map_or("The search page", |e| e.name());
                (
                    if self.wall().is_some() {
                        format!("Open {name}")
                    } else {
                        name.to_owned()
                    },
                    mark.is_none().then_some(Sign::Outside),
                )
            }
        };
        Foot {
            words: words.into(),
            sign,
            mark,
            shelf,
            scale,
        }
    }

    pub(super) fn page_row(
        &self,
        i: usize,
        page: &Page,
        icon: Option<Arc<RenderImage>>,
        picture: Still,
        shelf: Shelf,
        scale: Scale,
    ) -> PageRow {
        let site = match &page.by {
            Some(by) if !by.is_empty() => format!("{}, {by}", page.site),
            _ => page.site.clone(),
        };
        // Under the name of a thing, what tells its pages apart is the site.
        let of_name = |now: &Now| zephium_search::same(&page.title, &now.row.name());
        let (title, site, words) = if !site.is_empty() && self.now.as_ref().is_some_and(of_name) {
            let words = page.text.as_ref().unwrap_or(&page.title);
            (site, String::new(), words.clone())
        } else {
            (
                page.title.clone(),
                site,
                page.text.clone().unwrap_or_default(),
            )
        };
        PageRow {
            first: i == 0 && !(site.is_empty() && page.site.is_empty()),
            title: title.into(),
            site: site.into(),
            aside: page.when.clone().unwrap_or_default().into(),
            price: regional(page.price.as_deref().unwrap_or_default()).into(),
            words: words.into(),
            icon,
            picture,
            wide: 0.,
            slim_from: self.is_beside().then_some(self.breadth.list),
            shelf,
            scale,
        }
    }

    pub(super) fn clip_row(clip: &Clip, picture: Still, shelf: Shelf, scale: Scale) -> ClipRow {
        ClipRow {
            title: clip.title.clone().into(),
            by: [Some(&clip.by), clip.when.as_ref()]
                .into_iter()
                .flatten()
                .filter(|w| !w.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join("  ·  ")
                .into(),
            length: clip.length.clone().unwrap_or_default().into(),
            picture,
            wide: 0.,
            shelf,
            scale,
        }
    }

    pub(super) fn short(
        sheet: &Sheet,
        kind: Beside,
        i: usize,
        shelf: Shelf,
        scale: Scale,
    ) -> Option<Short> {
        let (words, end) = match kind {
            Beside::Asks => (sheet.asks.get(i)?.clone(), String::new()),
            Beside::Offers => {
                let offer = sheet.offers.get(i)?;
                (offer.shop.clone(), regional(&offer.price))
            }
            Beside::Clips | Beside::Voices => return None,
        };
        Some(Short {
            words: words.into(),
            end: end.into(),
            wide: 0.,
            shelf,
            scale,
        })
    }
}
