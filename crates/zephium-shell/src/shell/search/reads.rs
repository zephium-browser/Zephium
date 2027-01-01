//! The pictures of a search and the marks of its sites. They come from the
//! page of results itself or from the engine that made it. Who else is asked,
//! and for what, is said in two places: `sharpen` for the still of a film, and
//! `told` for the few pages that stand large.

use super::place::Beside;
use super::*;
use gpui::Hsla;
use std::future::Future;
use url::Url;
use zephium_search::{Clip, PageTile, Picture, Pictures};
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::Still;
use zephium_ui::tokens::motion;

use crate::media::{bytes, Cache};

/// The most pictures asked for to fill a band.
const SHOTS: usize = 12;
const PICTURE_TIME: Duration = Duration::from_secs(8);
/// The first picture of a thing is looked at large.
pub(super) const LARGE: u32 = 1280;
/// Those that came with the page are small already.
const STILL: u32 = 480;
/// How large the mark of a site is read.
pub(in crate::shell) const ICON: u32 = 64;
/// One that stands beside a name.
pub(super) const CREST: u32 = 192;
/// A picture this small would only be blown up. A tall or a wide one may be
/// slim, as a thing photographed alone often is.
const SMALLEST: i32 = 72;
const SLIMMEST: i32 = 40;
/// Bytes of pictures kept ready to draw.
const KEPT: usize = crate::media::PICTURE_BYTES;

#[derive(Clone)]
pub(in crate::shell) struct Ready {
    image: Arc<RenderImage>,
    ground: Option<Hsla>,
    /// The same taken off the light ground it was photographed on, and how
    /// light it is by itself. Only of what is sold.
    alone: Option<(Arc<RenderImage>, f32)>,
    /// When it came into a place that was kept for it.
    pub(super) since: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Reads {
    pub reader: Option<Arc<Pictures>>,
    /// Pictures on their way; dropping one stops the read.
    coming: HashMap<Url, Task<()>>,
    ready: Cache<Url, Ready, KEPT>,
    failed: HashSet<Url>,
    captured: HashSet<Url>,
    /// What the page of results is about to show, and nobody else may.
    of_page: Vec<Url>,
    /// Those that show something that is sold.
    goods: HashSet<Url>,
    /// Those of them that were there before that was known. They are taken off
    /// their ground once, and are not shown on it until then.
    cut: HashMap<Url, Option<Task<()>>>,
    /// Drawn in this frame, so never let go for another.
    used: HashSet<Url>,
    /// Nothing comes in slowly.
    pub calm: bool,
}

impl Ready {
    pub(super) fn new(image: Arc<RenderImage>) -> Self {
        Self {
            ground: ground(&image),
            image,
            alone: None,
            since: None,
        }
    }

    /// Something that is sold, which stands by itself where it is shown.
    fn sold(mut self) -> Self {
        self.alone = pixels(&self.image)
            .and_then(|pixels| crate::media::cut(&pixels))
            .map(|cut| (Arc::new(crate::media::render(cut.image)), cut.light));
        self
    }

    fn bytes(&self) -> usize {
        let alone = self.alone.as_ref().map_or(0, |(image, _)| bytes(image));
        bytes(&self.image) + alone
    }

    fn let_go(self, cx: &mut Context<SearchLayer>) {
        cx.drop_image(self.image, None);
        if let Some((alone, _)) = self.alone {
            cx.drop_image(alone, None);
        }
    }

    pub(super) fn image(&self) -> &RenderImage {
        &self.image
    }

    pub(super) fn shared(&self) -> Arc<RenderImage> {
        self.image.clone()
    }

    /// How wide it is over how high.
    pub(super) fn shape(&self) -> f32 {
        crate::media::aspect(&self.image)
    }

    /// One that was taken as a page shows it.
    fn of_page(tile: PageTile) -> Option<(Url, Self)> {
        let image = image::RgbaImage::from_raw(tile.width, tile.height, tile.rgba)?;
        Some((tile.url, Self::new(Arc::new(crate::media::render(image)))))
    }

    /// The same beside the interface, for a picture that is looked at large.
    pub(in crate::shell) async fn drawn(tile: PageTile) -> Option<Self> {
        let draws = move || {
            let (_, ready) = Self::of_page(tile)?;
            let size = ready.image.size(0);
            is_large_enough(size.width.0, size.height.0).then_some(ready)
        };
        tokio::task::spawn_blocking(draws).await.ok()?
    }
}

fn pixels(image: &RenderImage) -> Option<image::RgbaImage> {
    let size = image.size(0);
    let mut all = image.as_bytes(0)?.to_vec();
    all.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p.swap(0, 2));
    image::RgbaImage::from_raw(
        size.width.0.cast_unsigned(),
        size.height.0.cast_unsigned(),
        all,
    )
}

fn is_large_enough(width: i32, height: i32) -> bool {
    width.max(height) >= SMALLEST && width.min(height) >= SLIMMEST
}

/// Prepared on the search worker. Only the open search owns these images.
#[derive(Clone)]
pub(in crate::shell) struct Prepared {
    pub subject: Arc<Subject>,
    tiles: Vec<(Url, Ready)>,
}
impl Prepared {
    pub fn new(mut subject: Subject) -> Self {
        let tiles = subject.take_tiles().into_iter();
        let tiles = tiles.filter_map(|tile| {
            let (url, ready) = Ready::of_page(Arc::unwrap_or_clone(tile))?;
            let is_sold = zephium_search::only_page_shows(&url);
            Some((url, if is_sold { ready.sold() } else { ready }))
        });
        let tiles = tiles.collect::<Vec<_>>().into_iter();
        let stills = subject.take_stills().into_iter().filter_map(|still| {
            let image = crate::media::decode(&still.bytes, STILL)?;
            Some((still.url, Ready::new(Arc::new(image)).sold()))
        });
        let tiles = tiles.chain(stills.collect::<Vec<_>>()).collect();
        Self {
            subject: Arc::new(subject),
            tiles,
        }
    }
}
impl Reads {
    pub(in crate::shell) fn receive(
        &mut self,
        prepared: Prepared,
        cx: &mut Context<SearchLayer>,
    ) -> Arc<Subject> {
        for (url, mut ready) in prepared.tiles {
            if self.captured.contains(&url) && self.ready.get(&url).is_some() {
                continue;
            }
            // Its place has been kept for it.
            let is_awaited = self.coming.remove(&url).is_some();
            ready.since = is_awaited.then(Instant::now);
            self.captured.insert(url.clone());
            self.keep(url, ready, cx);
        }
        prepared.subject
    }

    pub(super) fn keep(&mut self, url: Url, ready: Ready, cx: &mut Context<SearchLayer>) {
        self.failed.remove(&url);
        let size = ready.bytes();
        let (used, captured) = (&self.used, &self.captured);
        let held = |url: &Url| used.contains(url) || captured.contains(url);
        self.ready
            .insert_beside(url, ready, size, held, |old| old.let_go(cx));
    }

    /// It did not come, and is not asked for again.
    pub(super) fn is_lost(&self, url: &Url) -> bool {
        self.failed.contains(url)
    }

    /// Some pictures only exist as they were on the page.
    pub(super) fn only_captured(&mut self, subject: &Subject) {
        for url in subject.page_pictures() {
            self.captured.insert(url.clone());
            if self.ready.get(url).is_none() {
                self.failed.insert(url.clone());
            }
        }
    }

    /// A picture that only the page it is on can give. True if it still has to.
    pub(super) fn expect(&mut self, url: &Url) -> bool {
        self.failed.remove(url);
        self.captured.insert(url.clone());
        let is_there = self.ready.get(url).is_some();
        if !is_there {
            self.coming.insert(url.clone(), Task::ready(()));
        }
        !is_there
    }

    /// Waits for what the page of results still shows. What it showed no more
    /// of is lost.
    pub(super) fn wait_for_page(&mut self, awaits: &[Url]) {
        let before = std::mem::replace(&mut self.of_page, awaits.to_vec());
        for url in before.into_iter().filter(|url| !awaits.contains(url)) {
            if self.coming.remove(&url).is_some() {
                self.failed.insert(url);
            }
        }
        for url in awaits {
            self.expect(url);
        }
    }

    /// It came, or the page has none. False when nobody waits for it.
    pub(super) fn comes(
        &mut self,
        url: Url,
        picture: Option<Ready>,
        cx: &mut Context<SearchLayer>,
    ) -> bool {
        let is_awaited = self.coming.remove(&url).is_some();
        match picture.filter(|_| is_awaited) {
            Some(mut ready) => {
                ready.since = Some(Instant::now());
                self.keep(url, ready, cx);
            }
            None if is_awaited => _ = self.failed.insert(url),
            None => {}
        }
        is_awaited
    }

    /// Those that are nowhere are not waited for.
    pub(super) fn give_up<'a>(&mut self, urls: impl Iterator<Item = &'a Url>) {
        for url in urls {
            if !self.awaits(url) {
                self.failed.insert(url.clone());
            }
        }
    }

    /// Nothing holds on to these any more, and nobody waits for them.
    pub(super) fn release<'a>(&mut self, urls: impl Iterator<Item = &'a Url>) {
        for url in urls {
            self.captured.remove(url);
            self.coming.remove(url);
            self.failed.remove(url);
        }
    }

    /// Lets go of these at once.
    pub(super) fn forget(
        &mut self,
        urls: impl Iterator<Item = Url>,
        cx: &mut Context<SearchLayer>,
    ) {
        for url in urls {
            self.release(std::iter::once(&url));
            self.used.remove(&url);
            if let Some(old) = self.ready.remove(&url) {
                old.let_go(cx);
            }
        }
    }

    /// One that is there, with its ground.
    pub(super) fn ready(&self, url: &Url) -> Option<Ready> {
        self.ready.get(url).cloned()
    }

    /// One that another search has already.
    pub(super) fn lend(&mut self, url: Url, ready: Ready, cx: &mut Context<SearchLayer>) {
        if self.ready.get(&url).is_none() {
            self.captured.insert(url.clone());
            self.keep(url, ready, cx);
        }
    }

    pub fn clear(&mut self, cx: &mut Context<SearchLayer>) {
        for old in self.ready.drain() {
            old.let_go(cx);
        }
        self.goods.clear();
        self.cut.clear();
        self.coming.clear();
        self.failed.clear();
        self.captured.clear();
        self.of_page.clear();
        self.used.clear();
    }

    /// It is there, and is being taken off its ground.
    pub fn is_cut(&self, url: &Url) -> bool {
        self.cut.get(url).is_some_and(Option::is_some)
    }

    /// How far a picture that is there has come in.
    pub fn seen(&self, url: &Url) -> f32 {
        let since = self.ready.get(url).and_then(|r| r.since);
        match since.filter(|_| !self.calm) {
            Some(at) => {
                let part = at.elapsed().as_secs_f32() / motion::lead().as_secs_f32();
                arrival(part, 0.)
            }
            None => 1.,
        }
    }

    /// Whether a picture still comes in.
    pub fn fading(&self) -> bool {
        let new = |r: &Ready| r.since.is_some_and(|at| at.elapsed() < motion::lead());
        !self.calm && self.ready.values().any(new)
    }

    /// It is there or on its way.
    pub fn awaits(&self, url: &Url) -> bool {
        self.ready.get(url).is_some() || self.coming.contains_key(url)
    }

    /// It is there, or it can be asked for and nobody said no.
    pub fn may_come(&self, url: &Url) -> bool {
        self.awaits(url) || self.reader.is_some() && !self.failed.contains(url)
    }

    /// A picture that is there.
    pub fn still(&self, url: &Url) -> Option<Arc<RenderImage>> {
        self.ready.get(url).map(|r| r.image.clone())
    }

    /// Something that is sold, by itself on a ground it can be seen on.
    pub fn alone(&self, url: &Url, dark: bool) -> Option<(Arc<RenderImage>, Hsla)> {
        let (image, light) = self.ready.get(url)?.alone.as_ref()?;
        Some((image.clone(), crate::media::stand(*light, dark)))
    }

    pub fn ground(&self, url: &Url) -> Option<Hsla> {
        self.ready.get(url)?.ground
    }

    /// Whether any picture is still on its way.
    pub fn reading(&self) -> bool {
        !self.coming.is_empty()
    }

    pub fn frame(&mut self) {
        self.used.clear();
    }

    pub fn trim(&mut self, cx: &mut Context<SearchLayer>) {
        self.ready.trim(
            |url| self.used.contains(url) || self.captured.contains(url),
            |old| old.let_go(cx),
        );
    }

    pub fn show(&mut self, url: &Url) {
        self.used.insert(url.clone());
    }
}

/// Runs `work` beside the interface and stops it when nobody waits for it.
pub(in crate::shell) async fn beside<T: Send + 'static>(
    time: Duration,
    work: impl Future<Output = Option<T>> + Send + 'static,
) -> Option<T> {
    if time.is_zero() {
        return None;
    }
    let mut set = tokio::task::JoinSet::new();
    set.spawn(async move { tokio::time::timeout(time, work).await.ok().flatten() });
    set.join_next().await?.ok()?
}

/// How long the picture of something that was found is waited for.
pub(in crate::shell) const SHOWN: Duration = Duration::from_secs(12);

/// Its picture, from the first of these places that has one.
pub(in crate::shell) async fn shown_at(
    reader: &zephium_search::Pictures,
    shows: &[zephium_core::product::ShownAt],
) -> Option<Vec<u8>> {
    for at in shows {
        let Ok(url) = at.url.parse() else { continue };
        let picture = match at.page {
            true => reader.of_page(&url).await.ok(),
            false => Some(zephium_search::Picture {
                url,
                width: None,
                height: None,
                shape: None,
            }),
        };
        let Some(picture) = picture else { continue };
        if let Ok(fetched) = reader.fetch(&picture).await {
            return Some(fetched.image().bytes.to_vec());
        }
    }
    None
}

/// The tone around a thing photographed alone, when its whole rim has one.
/// A mark without a ground gets the one it can be seen on.
pub(in crate::shell) fn ground(image: &RenderImage) -> Option<Hsla> {
    let size = image.size(0);
    let (w, h) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
    let bytes = image.as_bytes(0)?;
    if w < 8 || h < 8 || bytes.len() < w * h * 4 {
        return None;
    }
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [bytes[i + 2], bytes[i + 1], bytes[i], bytes[i + 3]]
    };
    let (right, bottom) = (w - 1, h - 1);
    let rim: Vec<[u8; 4]> = (0..=8)
        .flat_map(|i| {
            let (x, y) = (right * i / 8, bottom * i / 8);
            [at(x, 0), at(x, bottom), at(0, y), at(right, y)]
        })
        .collect();
    let clear = rim.iter().filter(|p| p[3] < 32).count();
    if clear * 3 > rim.len() {
        let mut light = (0f32, 0f32);
        for p in bytes[..w * h * 4].as_chunks::<4>().0.iter().step_by(7) {
            let a = f32::from(p[3]);
            light.0 += (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])) / 3. * a;
            light.1 += a;
        }
        let dark = light.1 > 0. && light.0 / light.1 < 150.;
        return Some(zephium_ui::parts::found::ground_for(dark));
    }
    let first = rim[0];
    let near = |p: &[u8; 4]| (0..3).all(|i| p[i].abs_diff(first[i]) <= 7) && p[3] > 250;
    rim.iter().all(near).then(|| {
        gpui::Rgba {
            r: f32::from(first[0]) / 255.,
            g: f32::from(first[1]) / 255.,
            b: f32::from(first[2]) / 255.,
            a: 1.,
        }
        .into()
    })
}

impl SearchLayer {
    /// A picture that was read elsewhere.
    #[cfg(test)]
    pub(in crate::shell) fn prime(&mut self, url: Url, image: RenderImage, cx: &mut Context<Self>) {
        self.reads.coming.remove(&url);
        self.reads.captured.insert(url.clone());
        let ready = Ready::new(Arc::new(image));
        let is_sold = self.reads.goods.contains(&url);
        let ready = if is_sold { ready.sold() } else { ready };
        self.reads.keep(url, ready, cx);
        cx.notify();
    }

    /// A picture that is on its way until it is primed or lost.
    #[cfg(test)]
    pub(in crate::shell) fn expect(&mut self, url: Url) {
        self.reads.coming.insert(url, Task::ready(()));
    }

    #[cfg(test)]
    pub(in crate::shell) fn lose(&mut self, url: &Url, cx: &mut Context<Self>) {
        self.reads.coming.remove(url);
        self.reads.failed.insert(url.clone());
        self.lacks(url, cx);
    }

    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub(in crate::shell) fn picture_bytes(&self) -> usize {
        self.reads.ready.values().map(Ready::bytes).sum::<usize>()
    }

    /// Asks for every picture the open search will show.
    pub(super) fn ask_for_pictures(&mut self, cx: &mut Context<Self>) {
        if self.has_steps() {
            return self.ask_for_steps(cx);
        }
        if self.both().is_some() {
            return self.ask_for_both(cx);
        }
        self.ask_for_told(cx);
        let Some(now) = &self.now else { return };
        let sheet = now.row.sheet.clone();
        let first = sheet.first_pages().max(zephium_search::FIRST_PAGES);
        let pages = || sheet.pages.iter().take(first);
        let clips = sheet.clips.iter().filter_map(|c| c.icon.as_ref());
        for icon in pages().filter_map(|p| p.icon.as_ref()).chain(clips) {
            self.load(icon, ICON, cx);
        }
        for badge in sheet.badges() {
            self.load(badge, ICON * 2, cx);
        }
        let small = pages()
            .map(|p| &p.picture)
            .chain(sheet.brought.iter().map(|it| &it.page.picture))
            .chain(sheet.clips.iter().map(|c| &c.picture));
        for picture in small.flatten() {
            self.load(&picture.url, 256, cx);
        }
        // What is sold stands by itself, whoever has the picture of it.
        let form = zephium_search::form::Form::of(&sheet, zephium_search::form::Computer::here());
        let is_ware = form.sort == zephium_search::form::Sort::Ware;
        let picks = sheet.picks.iter().filter_map(|pick| pick.picture.as_ref());
        let shots = sheet.shots.iter().take(1).filter(|_| is_ware);
        let goods = picks.clone().chain(shots.map(|shot| &shot.picture));
        let goods = goods.chain(sheet.wares.iter().filter_map(|w| w.picture.as_ref()));
        self.reads
            .goods
            .extend(goods.map(|picture| picture.url.clone()));
        let known = sheet
            .things
            .iter()
            .filter_map(|thing| thing.pictures.first());
        for url in known.filter_map(|url| Url::parse(url).ok()) {
            self.reads.goods.insert(url.clone());
            self.load(&url, 720, cx);
        }
        for picture in picks {
            self.load(&picture.url, 400, cx);
        }
        self.cut_goods(cx);
        self.load_shots(&sheet, SHOTS, cx);
        for ware in sheet.wares.iter().filter_map(|w| w.picture.as_ref()) {
            match zephium_search::only_page_shows(&ware.url) {
                true => self.reads.give_up(std::iter::once(&ware.url)),
                false => self.load(&ware.url, 400, cx),
            }
        }
    }

    /// The still of a clip as good as it is there.
    pub(super) fn still_of(&self, clip: &Clip) -> Still {
        let sharp = clip
            .sharper()
            .filter(|url| self.reads.ready.get(url).is_some());
        match (&clip.picture, sharp) {
            (Some(small), Some(url)) => self.picture(Some(&Picture {
                url,
                ..small.clone()
            })),
            (small, _) => self.picture(small.as_ref()),
        }
    }

    /// Whether the site a film is at may be asked for its still.
    pub(super) fn may_ask_films(&self, is_pointed: bool) -> bool {
        let reader = self.reads.reader.as_ref();
        let engine = self.subject().and_then(|subject| subject.engine());
        reader.is_some_and(|reader| reader.has_films())
            && zephium_search::may_sharpen(engine, is_pointed)
    }

    /// Asks for a better still of a clip that is in view.
    pub(super) fn sharpen(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if spot == Spot::Film {
            return self.sharpen_film(cx);
        }
        let Spot::Side(group, i) = spot else { return };
        if !matches!(self.laid.sides.get(group), Some((Beside::Clips, _))) {
            return;
        }
        let is_pointed = [self.over, self.cursor].contains(&Some(spot));
        let clip = self.sheet().and_then(|sheet| sheet.clips.get(i));
        let clip = clip.filter(|clip| clip.picture.is_some());
        let sharp = clip.and_then(Clip::sharper);
        if let Some(url) = sharp.filter(|_| self.may_ask_films(is_pointed)) {
            self.load(&url, STILL, cx);
        }
    }

    /// Takes what is sold off its ground where its picture came first.
    fn cut_goods(&mut self, cx: &mut Context<Self>) {
        let goods = self.reads.goods.iter();
        let goods = goods.filter(|url| !self.reads.cut.contains_key(*url));
        let due = goods.filter_map(|url| {
            let ready = self.reads.ready.get(url)?;
            ready.alone.is_none().then(|| (url.clone(), ready.clone()))
        });
        for (url, ready) in due.collect::<Vec<_>>() {
            if cfg!(test) {
                self.reads.cut.insert(url.clone(), None);
                self.reads.keep(url, ready.sold(), cx);
                continue;
            }
            let cut = cx.background_executor().spawn(async move { ready.sold() });
            let own = url.clone();
            let task = cx.spawn(async move |this, cx| {
                let ready = cut.await;
                let _ = this.update(cx, |this, cx| {
                    this.reads.cut.insert(own.clone(), None);
                    if this.reads.ready.get(&own).is_some() {
                        this.reads.keep(own, ready, cx);
                    }
                    cx.notify();
                });
            });
            self.reads.cut.insert(url, Some(task));
        }
    }

    pub(super) fn load_shots(&mut self, sheet: &Sheet, most: usize, cx: &mut Context<Self>) {
        for (i, shot) in sheet.shots.iter().take(most).enumerate() {
            let side = if i == 0 { LARGE } else { 720 };
            self.load(&shot.picture.url, side, cx);
        }
    }

    pub(super) fn load(&mut self, url: &Url, side: u32, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone() else {
            return;
        };
        if self.reads.captured.contains(url)
            || self.reads.failed.contains(url)
            || self.reads.coming.contains_key(url)
            || self.reads.ready.get(url).is_some()
        {
            return;
        }
        let picture = Picture {
            url: url.clone(),
            width: None,
            height: None,
            shape: None,
        };
        let url = url.clone();
        let there = url.clone();
        let is_sold = self.reads.goods.contains(&url);
        let task = cx.spawn(async move |this, cx| {
            let image = beside(PICTURE_TIME, async move {
                let fetched = reader.fetch(&picture).await.ok()?.image();
                tokio::task::spawn_blocking(move || {
                    let image = crate::media::decode(&fetched.bytes, side)?;
                    let size = image.size(0);
                    let is_mark = side <= ICON || side == CREST;
                    if !is_mark && !is_large_enough(size.width.0, size.height.0) {
                        return None;
                    }
                    let ready = Ready::new(Arc::new(image));
                    Some(if is_sold { ready.sold() } else { ready })
                })
                .await
                .ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.reads.coming.remove(&url);
                match image {
                    Some(mut ready) => {
                        ready.since = Some(Instant::now());
                        this.walls.knows(&url);
                        this.reads.keep(url, ready, cx);
                        if this.laid.awaited {
                            this.lay(cx);
                        }
                        cx.notify();
                    }
                    None => {
                        this.reads.failed.insert(url.clone());
                        this.lacks(&url, cx);
                    }
                }
            });
        });
        self.reads.coming.insert(there, task);
    }
}
