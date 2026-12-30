//! What the few pages that stand large say of themselves: the picture they
//! share and their first words, read plainly and without being opened. It is
//! asked for once, never from a private window, and only what stands large is
//! asked for. What is not there in time stays out: nothing that is read
//! already moves away for it.

use super::reads::{beside, ground, Ready};
use super::*;
use url::Url;
use zephium_search::form::{Computer, Form, Large};
use zephium_search::{Page, Told};

/// How long a page has for its words before what was found is shown alone.
pub(super) const WORDS: Duration = Duration::from_secs(1);
/// And how long it is waited for at all.
const PAGE: Duration = Duration::from_secs(6);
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
        picture: Option<(Url, f32)>,
        since: Instant,
    },
    Silent,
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
        self.asking.clear();
        self.known
            .retain(|_, lead| !matches!(lead, Lead::Coming(_)));
        self.order.retain(|key| self.known.contains_key(key));
    }

    pub(super) fn is_coming(&self) -> bool {
        !self.asking.is_empty()
    }
}

/// Whether it shows something. A mark on an empty ground says less than the
/// name beside it. One that stands large has to fill more of itself.
fn shows(image: &RenderImage, large: bool) -> bool {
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
    let rim = rim.to_rgb();
    let rim = [rim.b, rim.g, rim.r].map(|part| (part * 255.).round() as i32);
    let pixels = bytes.as_chunks::<4>().0.iter().step_by(17);
    let (mut all, mut other) = (0usize, 0usize);
    for pixel in pixels {
        all += 1;
        let far = (0..3).any(|i| (i32::from(pixel[i]) - rim[i]).abs() > 18);
        other += usize::from(far && pixel[3] > 40);
    }
    other * if large { 5 } else { 8 } > all
}

impl SearchLayer {
    pub(super) fn lead(&self, page: &Page) -> Option<&Lead> {
        self.leads.known.get(&key(page.url.as_str()))
    }

    /// The pages that stand large, and how large.
    fn leading(form: &Form) -> Vec<(usize, u32)> {
        match (form.large, form.shared) {
            (Large::Own, Some(of)) => vec![(of, LARGE)],
            _ => form.reads.iter().map(|i| (*i, ROW)).collect(),
        }
    }

    pub(super) fn ask_for_told(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone().filter(|r| r.has_films()) else {
            return;
        };
        let Some(sheet) = self.sheet().cloned() else {
            return;
        };
        let form = Form::of(&sheet, Computer::here());
        for (i, side) in Self::leading(&form) {
            let page = &sheet.pages[i];
            let own = key(page.url.as_str());
            let Some(door) = page.door.clone() else {
                continue;
            };
            match self.leads.known.get(&own) {
                None => {}
                // Its picture was let go with the search.
                Some(Lead::Told {
                    picture: Some((url, _)),
                    ..
                }) => {
                    let url = url.clone();
                    self.load(&url, side, cx);
                    continue;
                }
                Some(_) => continue,
            }
            self.leads.set(own, Lead::Coming(Instant::now()));
            let (title, passage) = (page.title.clone(), page.text.clone());
            let reader = reader.clone();
            let task = cx.spawn(async move |this, cx| {
                let read = beside(PAGE, async move {
                    let told = reader.told(&door, &title, passage.as_deref()).await.ok()?;
                    let picture = match &told.picture {
                        Some(picture) => reader.fetch(picture).await.ok(),
                        None => None,
                    };
                    let picture = match picture {
                        Some(fetched) => {
                            let draws = move || {
                                let image = crate::media::decode(&fetched.image().bytes, side)?;
                                shows(&image, side == LARGE).then(|| Ready::new(Arc::new(image)))
                            };
                            tokio::task::spawn_blocking(draws).await.ok().flatten()
                        }
                        None => None,
                    };
                    Some((told, picture))
                })
                .await;
                let _ = this.update(cx, |this, cx| this.hears(own, read, cx));
            });
            self.leads.asking.insert(own, task);
            // The words are not held back for a slow one.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WORDS).await;
                let _ = this.update(cx, |this, cx| {
                    if this.laid.form.is_some() && this.is_coming(own) {
                        this.lay(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// What it says, or that it says nothing.
    pub(super) fn hears(
        &mut self,
        own: u64,
        read: Option<(Told, Option<Ready>)>,
        cx: &mut Context<Self>,
    ) {
        self.leads.asking.remove(&own);
        let before = self.leads.known.get(&own);
        let in_time = match before {
            Some(Lead::Coming(since)) => since.elapsed() < WORDS || self.is_awaited(own),
            _ => true,
        };
        let lead = match read {
            Some((told, ready)) if in_time => {
                let url = told.picture.as_ref().map(|picture| picture.url.clone());
                let picture = url.zip(ready).map(|(url, mut ready)| {
                    let shape = ready.shape();
                    ready.since = Some(Instant::now());
                    self.reads.keep(url.clone(), ready, cx);
                    (url, shape)
                });
                Lead::Told {
                    told: Arc::new(told),
                    picture,
                    since: Instant::now(),
                }
            }
            _ => Lead::Silent,
        };
        self.leads.set(own, lead);
        if self.laid.form.is_some() {
            self.lay(cx);
        }
        cx.notify();
    }

    fn is_coming(&self, own: u64) -> bool {
        matches!(self.leads.known.get(&own), Some(Lead::Coming(_)))
    }

    /// Nothing else stands in the place that is kept for its picture.
    fn is_awaited(&self, own: u64) -> bool {
        let formed = self.laid.form.as_ref();
        self.is_large(own) && formed.is_some_and(|formed| formed.form.instead.is_none())
    }

    /// Whether it is the one thing, which has kept a place for its picture.
    fn is_large(&self, own: u64) -> bool {
        let formed = self.laid.form.as_ref();
        let page = formed.and_then(|formed| self.sheet()?.pages.get(formed.form.shared?));
        page.is_some_and(|page| key(page.url.as_str()) == own)
    }

    /// How far its words have come in, and whether they are still waited for.
    pub(super) fn told_seen(&self, page: &Page) -> f32 {
        match self.lead(page) {
            Some(Lead::Coming(since)) if since.elapsed() < WORDS => 0.,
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

    /// The pages that are asked, and what they said when they were read
    /// elsewhere.
    #[cfg(test)]
    pub(in crate::shell) fn leading_pages(sheet: &Sheet) -> Vec<Page> {
        let form = Form::of(sheet, Computer::here());
        let all = Self::leading(&form).into_iter();
        all.map(|(i, _)| sheet.pages[i].clone()).collect()
    }

    #[cfg(test)]
    pub(in crate::shell) fn prime_told(
        &mut self,
        page: &Page,
        told: Told,
        image: Option<RenderImage>,
        cx: &mut Context<Self>,
    ) {
        let large = self.is_large(key(page.url.as_str()));
        let image = image.filter(|image| shows(image, large));
        let image = image.map(|image| Ready::new(Arc::new(image)));
        self.hears(key(page.url.as_str()), Some((told, image)), cx);
    }
}
