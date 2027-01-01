//! What the few pages that stand large say of themselves: the picture they
//! share and their first words, read plainly and without being opened. It is
//! asked for once, never from a private window, and only what stands large is
//! asked for. What is not there in time stays out: nothing that is read
//! already moves away for it.

use super::parts::OWN;
use super::reads::{beside, ground, Ready, CREST};
use super::*;
use url::Url;
use zephium_search::form::{Computer, Form, Large, Seek};
use zephium_search::{Page, Picture, Told};
use zephium_ui::parts::found::Crest;

/// How long a page has for its words before what was found is shown alone.
pub(super) const WORDS: Duration = Duration::from_secs(1);
/// How long the place for its picture is kept where another could stand there.
pub(super) const HELD: Duration = Duration::from_secs(3);
/// And how long it is waited for at all, and after it for its pictures.
const PAGE: Duration = Duration::from_secs(6);
const PICTURE: Duration = Duration::from_secs(6);
/// The side its picture is decoded at, large and in a row of three.
const LARGE: u32 = 1280;
const ROW: u32 = 720;
/// A smaller one was not made to be looked at.
const LEAST: i32 = 380;
/// Those that were told of longest ago make room.
const KEPT: usize = 96;
/// How wide over how high nearly every shared picture is.
pub(super) const SHARED: f32 = 1.91;

#[derive(Clone)]
pub(super) enum Lead {
    /// Since then.
    Coming(Instant),
    Told {
        told: Arc<Told>,
        picture: Shared,
        since: Instant,
    },
    Silent,
}

/// The picture a page shares.
#[derive(Clone, PartialEq)]
pub(super) enum Shared {
    None,
    /// It has one, and its place is kept.
    Coming,
    There(Url, f32),
}

impl Shared {
    pub(super) fn there(&self) -> Option<(&Url, f32)> {
        match self {
            Self::There(url, shape) => Some((url, *shape)),
            _ => None,
        }
    }
}

/// The pictures of a page, once they were read.
#[derive(Default)]
pub(super) struct Pictured {
    pub picture: Option<Ready>,
    pub mark: Option<Ready>,
}

#[derive(Default)]
pub(super) struct Leads {
    known: HashMap<u64, Lead>,
    order: std::collections::VecDeque<u64>,
    asking: HashMap<u64, Task<()>>,
}

impl Leads {
    fn set(&mut self, key: u64, lead: Lead) {
        if self.known.insert(key, lead).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > KEPT
            && let Some(old) = self.order.pop_front()
        {
            self.known.remove(&old);
        }
    }

    /// Nobody looks at it any more. What did not come is asked for again.
    pub(super) fn stop(&mut self) {
        let asking = std::mem::take(&mut self.asking);
        self.known.retain(|key, _| !asking.contains_key(key));
        self.order.retain(|key| self.known.contains_key(key));
    }

    pub(super) fn is_coming(&self) -> bool {
        !self.asking.is_empty()
    }

    fn is_asked(&self, page: &Page) -> bool {
        self.asking.contains_key(&key(page.url.as_str()))
    }
}

/// Whether it shows something. A mark alone on white paper says less than the
/// name beside it. On a ground of its own it was made to be looked at, once
/// what it shows reaches over a good part of it.
fn shows(image: &RenderImage, large: bool) -> bool {
    const ACROSS: usize = 12;
    const DOWN: usize = 6;
    let size = image.size(0);
    let (w, h) = (size.width.0, size.height.0);
    if w < LEAST || h < LEAST / 3 || !(0.55..=3.2).contains(&(w as f32 / h as f32)) {
        return false;
    }
    let Some(rim) = ground(image) else {
        return true;
    };
    let Some(bytes) = image.as_bytes(0) else {
        return false;
    };
    let is_paper = rim.l > 0.92;
    let rim = rim.to_rgb();
    let rim = [rim.b, rim.g, rim.r].map(|part| (part * 255.).round() as i32);
    let (w, h) = (w as usize, h as usize);
    let (mut all, mut other) = (0usize, 0usize);
    let mut fields = [(0usize, 0usize); ACROSS * DOWN];
    let pixels = bytes.as_chunks::<4>().0.iter().enumerate();
    for (i, pixel) in pixels.step_by(17) {
        let far = (0..3).any(|n| (i32::from(pixel[n]) - rim[n]).abs() > 18) && pixel[3] > 40;
        let (x, y) = (i % w * ACROSS / w, i / w * DOWN / h);
        let Some(field) = fields.get_mut(y * ACROSS + x) else {
            continue;
        };
        field.0 += 1;
        field.1 += usize::from(far);
        all += 1;
        other += usize::from(far);
    }
    let held = fields.iter().filter(|(all, far)| far * 30 > *all).count();
    let is_full = other * if large { 5 } else { 8 } > all;
    is_full || !is_paper && held * 10 > fields.len() * 3
}

/// A picture as large as it is shown, if it is one to show.
async fn drawn(
    reader: &zephium_search::Pictures,
    picture: &Picture,
    side: u32,
    is_good: impl FnOnce(&RenderImage) -> bool + Send + 'static,
) -> Option<Ready> {
    let fetched = reader.fetch(picture).await.ok()?.image();
    let draws = move || {
        let image = crate::media::decode(&fetched.bytes, side)?;
        is_good(&image).then(|| Ready::new(Arc::new(image)))
    };
    tokio::task::spawn_blocking(draws).await.ok().flatten()
}

impl SearchLayer {
    pub(super) fn lead(&self, page: &Page) -> Option<&Lead> {
        self.leads.known.get(&key(page.url.as_str()))
    }

    /// The pages that are asked for an answer: two at once, and one more for
    /// each that has none.
    fn tried<'a>(&'a self, form: &'a Form, sheet: &'a Sheet) -> impl Iterator<Item = usize> + 'a {
        let is_out = |i: &usize| self.is_poor(&sheet.pages[*i], &sheet.seek);
        let out = form.reads.iter().filter(|i| is_out(i)).count();
        let most = match sheet.answered_by {
            None if sheet.held.is_empty() && sheet.picks.is_empty() => 2 + out.saturating_sub(1),
            // What they name is known. How it looks, and why, a test says that
            // can be read.
            None if sheet.picks.iter().any(|pick| pick.picture.is_none()) => 2,
            _ => 0,
        };
        form.reads.iter().copied().take(most)
    }

    /// It was asked and says nothing of what it was read for.
    fn is_poor(&self, page: &Page, seek: &Seek) -> bool {
        match self.lead(page) {
            Some(Lead::Silent) => true,
            Some(Lead::Told { told, .. }) => !told.answers(seek),
            _ => page.door.is_none(),
        }
    }

    /// The page that is read here: the likeliest one that answers, or that
    /// says enough, or the likeliest of all.
    pub(super) fn read_here(&self, form: &Form, sheet: &Sheet) -> Option<usize> {
        if sheet.answered_by.is_some() {
            return sheet.answered_by;
        }
        let mut all = form.reads.iter().copied();
        let good = |seek: &Seek| {
            let mut all = all.clone();
            all.find(|i| !self.is_poor(&sheet.pages[*i], seek))
        };
        let good = good(&sheet.seek).or_else(|| good(&Seek::Words));
        good.or_else(|| all.next())
    }

    /// One of them may still have what was asked.
    pub(super) fn may_answer(&self, form: &Form, sheet: &Sheet) -> bool {
        let is_near = |i: usize| match self.lead(&sheet.pages[i]) {
            Some(Lead::Coming(since)) => since.elapsed() < HELD,
            None => sheet.pages[i].door.is_some() && self.reads.reader.is_some(),
            _ => false,
        };
        self.tried(form, sheet).any(is_near) || sheet.held.is_empty() && self.wonders_still()
    }

    /// Takes the answer of the likeliest page that has one.
    pub(super) fn take_answer(&mut self) {
        let Some(sheet) = self.sheet().filter(|sheet| sheet.answered_by.is_none()) else {
            return;
        };
        if !matches!(sheet.seek, Seek::Two(_) | Seek::Best(_)) {
            return;
        }
        let form = Form::of(sheet, Computer::here());
        let answers = |i: usize| match self.lead(&sheet.pages[i])? {
            Lead::Told { told, .. } if told.answers(&sheet.seek) => Some((i, told.clone())),
            _ => None,
        };
        let all: Vec<_> = form.reads.iter().copied().filter_map(answers).collect();
        let most = if sheet.picks.is_empty() { 1 } else { all.len() };
        let Some(now) = self.now.as_mut() else { return };
        for (i, told) in all.iter().take(most) {
            Arc::make_mut(&mut now.row.sheet).take_answer(*i, told);
        }
    }

    /// The film that stands there where no page says enough.
    pub(super) fn seen_here(&self, form: &Form, sheet: &Sheet) -> Option<usize> {
        let is_shown = |i: &usize| {
            let clip = &sheet.clips[*i];
            let picture = clip.picture.as_ref();
            clip.sharper().is_some() && picture.is_some_and(|p| self.reads.awaits(&p.url))
        };
        let all_poor = form.reads.iter();
        let all_poor = all_poor
            .clone()
            .all(|i| self.is_poor(&sheet.pages[*i], &Seek::Words));
        let is_asked = form.sort == zephium_search::form::Sort::Question && all_poor;
        (0..sheet.clips.len()).filter(|_| is_asked).find(is_shown)
    }

    /// The pages that stand large, and how large. Of a thing that goes by a
    /// mark, its own page has that at least.
    fn leading(&self, form: &Form, sheet: &Sheet) -> Vec<(usize, Option<u32>)> {
        let mut all: Vec<_> = match form.large {
            Large::Own => {
                // The next one only where this one shows nothing.
                let shows = |i: &usize| !self.is_plain(&sheet.pages[*i]);
                let first = form.shared.iter().copied().find(shows);
                first.map(|i| (i, Some(LARGE))).into_iter().collect()
            }
            _ => self.tried(form, sheet).map(|i| (i, Some(ROW))).collect(),
        };
        if let Some(own) = form.crest()
            && all.iter().all(|(i, _)| *i != own)
        {
            all.push((own, None));
        }
        all
    }

    /// It was asked and has no picture of its own.
    fn is_plain(&self, page: &Page) -> bool {
        matches!(
            self.lead(page),
            Some(
                Lead::Silent
                    | Lead::Told {
                        picture: Shared::None,
                        ..
                    }
            )
        ) || page.door.is_none()
    }

    /// The mark a thing goes by, as large as its name. Until its page has said
    /// where it is, its place is kept.
    pub(super) fn crest(&self, form: &Form, sheet: &Sheet) -> Option<Crest> {
        if let Some(there) = self.own_icon(sheet) {
            return Some(Crest::Whole(there, 1.));
        }
        let page = sheet.pages.get(form.crest()?)?;
        let mark = match self.lead(page) {
            Some(Lead::Coming(since)) if since.elapsed() < WORDS => return Some(Crest::Coming),
            Some(Lead::Told { told, .. }) => told.mark.as_ref(),
            _ => None,
        };
        let is_near = |url: &Url| self.reads.still(url).is_none() && self.leads.is_asked(page);
        if mark.is_some_and(is_near) {
            return Some(Crest::Coming);
        }
        let whole = mark.and_then(|url| Some((self.reads.still(url)?, self.reads.seen(url))));
        match whole.filter(|(image, _)| image.size(0).width.0 >= OWN) {
            Some((image, seen)) => Some(Crest::Whole(image, seen)),
            None => {
                let at = page.at.as_ref().unwrap_or(&page.url);
                let icon = self.site_icon(&page.url, page.icon.as_ref());
                icon.or_else(|| self.site_icon(at, None)).map(Crest::Small)
            }
        }
    }

    pub(super) fn ask_for_told(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone().filter(|r| r.has_films()) else {
            return;
        };
        let Some(sheet) = self.sheet().cloned() else {
            return;
        };
        self.wonder(cx);
        let form = Form::of(&sheet, Computer::here());
        for (i, side) in self.leading(&form, &sheet) {
            let page = &sheet.pages[i];
            let own = key(page.url.as_str());
            let Some(door) = page.door.clone() else {
                continue;
            };
            match self.leads.known.get(&own) {
                None => {}
                // Its pictures were let go with the search.
                Some(Lead::Told { told, picture, .. }) => {
                    let picture = picture.there().map(|(url, _)| url.clone());
                    let mark = told.mark.clone().filter(|_| form.crest() == Some(i));
                    if let Some((url, side)) = picture.zip(side) {
                        self.load(&url, side, cx);
                    }
                    if let Some(url) = mark {
                        self.load(&url, CREST, cx);
                    }
                    continue;
                }
                Some(_) => continue,
            }
            self.leads.set(own, Lead::Coming(Instant::now()));
            let (title, passage) = (page.title.clone(), page.text.clone());
            let seek = sheet.seek.clone();
            let has_crest = form.crest() == Some(i);
            let reader = reader.clone();
            let task = cx.spawn(async move |this, cx| {
                let read = beside(PAGE, {
                    let reader = reader.clone();
                    async move {
                        let told = reader.told(&door, &title, passage.as_deref(), &seek);
                        told.await.ok()
                    }
                });
                let told = read.await;
                let picture = told.as_ref().and_then(|told| told.picture.clone());
                let picture = picture.zip(side);
                let mark = told.as_ref().and_then(|told| told.mark.clone());
                let mark = mark.filter(|_| has_crest);
                let has_more = picture.is_some() || mark.is_some();
                let hears = |this: &mut Self, cx: &mut Context<Self>| {
                    this.hears(own, told, picture.is_some(), cx);
                };
                if this.update(cx, hears).is_err() || !has_more {
                    return;
                }
                let read = beside(PICTURE, async move {
                    let picture = async {
                        let (picture, side) = picture?;
                        let is_large = side == LARGE;
                        drawn(&reader, &picture, side, move |i| shows(i, is_large)).await
                    };
                    let mark = async {
                        let mark = Picture {
                            url: mark?,
                            width: None,
                            height: None,
                            shape: None,
                        };
                        drawn(&reader, &mark, CREST, |_| true).await
                    };
                    let (picture, mark) = tokio::join!(picture, mark);
                    Some(Pictured { picture, mark })
                });
                let read = read.await.unwrap_or_default();
                let _ = this.update(cx, |this, cx| this.sees(own, read, cx));
            });
            self.leads.asking.insert(own, task);
            // The words are not held back for a slow one, nor the place for ever.
            cx.spawn(async move |this, cx| {
                for wait in [WORDS, HELD - WORDS] {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.laid.form.is_some() && this.is_coming(own) {
                            this.lay(cx);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    /// What the pages of the open search show of themselves.
    pub(super) fn told_pictures(&self, sheet: &Sheet) -> Vec<Url> {
        let leads = sheet.pages.iter().filter_map(|page| self.lead(page));
        let urls = leads.flat_map(|lead| match lead {
            Lead::Told { told, picture, .. } => {
                let own = picture.there().map(|(url, _)| url.clone());
                [own, told.mark.clone()]
            }
            _ => [None, None],
        });
        urls.flatten().collect()
    }

    /// What it says, or that it says nothing. Its picture comes after its
    /// words.
    pub(super) fn hears(
        &mut self,
        own: u64,
        told: Option<Told>,
        pictured: bool,
        cx: &mut Context<Self>,
    ) {
        let in_time = match self.leads.known.get(&own) {
            Some(Lead::Coming(since)) => {
                let waited = since.elapsed();
                waited < WORDS || self.is_awaited(own, waited) || waited < HELD && self.is_read(own)
            }
            _ => true,
        };
        let lead = match told.filter(|_| in_time) {
            Some(told) => Lead::Told {
                told: Arc::new(told),
                picture: match pictured {
                    true => Shared::Coming,
                    false => Shared::None,
                },
                since: Instant::now(),
            },
            None => Lead::Silent,
        };
        if !pictured || matches!(lead, Lead::Silent) {
            self.leads.asking.remove(&own);
        }
        self.leads.set(own, lead);
        self.lay_told(cx);
        // Where it says too little the next one is asked.
        self.ask_for_told(cx);
    }

    /// Its pictures are there. Where there is none to show, the place that was
    /// kept for it closes.
    pub(super) fn sees(&mut self, own: u64, read: Pictured, cx: &mut Context<Self>) {
        self.leads.asking.remove(&own);
        let Some(Lead::Told { told, picture, .. }) = self.leads.known.get_mut(&own) else {
            return;
        };
        let url = told.picture.as_ref().map(|picture| picture.url.clone());
        let mark = told.mark.clone().zip(read.mark);
        let ready = url.zip(read.picture);
        *picture = match &ready {
            Some((url, ready)) => Shared::There(url.clone(), ready.shape()),
            None => Shared::None,
        };
        for (url, mut ready) in mark.into_iter().chain(ready) {
            ready.since = Some(Instant::now());
            self.reads.keep(url, ready, cx);
        }
        self.lay_told(cx);
        // Where it shows nothing the next one is asked.
        self.ask_for_told(cx);
    }

    fn lay_told(&mut self, cx: &mut Context<Self>) {
        if self.laid.form.is_some() {
            self.lay(cx);
        }
        cx.notify();
    }

    fn is_coming(&self, own: u64) -> bool {
        matches!(self.leads.known.get(&own), Some(Lead::Coming(_)))
    }

    /// Nothing else stands in the place that is kept for its picture.
    fn is_awaited(&self, own: u64, waited: Duration) -> bool {
        let formed = self.laid.form.as_ref();
        let is_free = |formed: &super::form::Formed| formed.form.instead.is_none();
        self.is_large(own) && (waited < HELD || formed.is_some_and(is_free))
    }

    /// It stands where the page is read that answers.
    fn is_read(&self, own: u64) -> bool {
        let formed = self.laid.form.iter();
        let read = formed.flat_map(|formed| &formed.form.reads);
        let mut read = read.filter_map(|i| self.sheet()?.pages.get(*i));
        read.any(|page| key(page.url.as_str()) == own)
    }

    /// Whether it is the one thing, which has kept a place for its picture.
    fn is_large(&self, own: u64) -> bool {
        let formed = self.laid.form.as_ref();
        let shared = formed.iter().flat_map(|formed| &formed.form.shared);
        let mut pages = shared.filter_map(|i| self.sheet()?.pages.get(*i));
        pages.any(|page| key(page.url.as_str()) == own)
    }

    /// How far its words have come in, and whether they are still waited for.
    pub(super) fn told_seen(&self, page: &Page) -> f32 {
        match self.lead(page) {
            Some(Lead::Coming(since)) if since.elapsed() < HELD => 0.,
            Some(Lead::Told { since, .. }) if !self.reads.calm => {
                let part = since.elapsed().as_secs_f32()
                    / zephium_ui::tokens::motion::lead().as_secs_f32();
                zephium_ui::movement::arrival(part, 0.)
            }
            _ => 1.,
        }
    }

    pub(super) fn told_fading(&self) -> bool {
        let lead = zephium_ui::tokens::motion::lead();
        let new =
            |known: &Lead| matches!(known, Lead::Told { since, .. } if since.elapsed() < lead);
        !self.reads.calm && self.leads.known.values().any(new)
    }

    /// How many of the pages that stand large show the picture they share.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn shared_pictures(&self) -> usize {
        let Some(sheet) = self.sheet() else { return 0 };
        let form = Form::of(sheet, Computer::here());
        let leads = self.leading(&form, sheet).into_iter();
        let leads = leads.filter_map(|(i, _)| self.lead(&sheet.pages[i]));
        leads
            .filter(|lead| matches!(lead, Lead::Told { picture, .. } if picture.there().is_some()))
            .count()
    }

    /// The pages that are asked, and what they said when they were read
    /// elsewhere.
    #[cfg(test)]
    pub(in crate::shell) fn leading_pages(sheet: &Sheet) -> Vec<Page> {
        let form = Form::of(sheet, Computer::here());
        let all = form
            .reads
            .iter()
            .copied()
            .chain(form.shared.iter().copied())
            .chain(form.crest());
        all.map(|i| sheet.pages[i].clone()).collect()
    }

    #[cfg(test)]
    pub(in crate::shell) fn prime_told(
        &mut self,
        page: &Page,
        told: Told,
        image: Option<RenderImage>,
        mark: Option<RenderImage>,
        cx: &mut Context<Self>,
    ) {
        let large = self.is_large(key(page.url.as_str()));
        let image = image.filter(|image| shows(image, large));
        let ready = |image| Ready::new(Arc::new(image));
        let own = key(page.url.as_str());
        self.hears(own, Some(told), image.is_some(), cx);
        let read = Pictured {
            picture: image.map(ready),
            mark: mark.map(ready),
        };
        self.sees(own, read, cx);
    }
}
