//! What a search showed, held small while the view is far from it. Its
//! pictures were taken from the page of results and nobody gives them a
//! second time, so they wait here until it is looked at again.

use super::pair::Lent;
use super::reads::Ready;
use super::*;
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageFormat, RgbaImage};
use url::Url;

/// So many searches keep what they showed. The others keep what the
/// workspace has of them.
const KEPT: usize = 64;
/// Letters in a picture stay sharp from here on.
const QUALITY: u8 = 84;
/// A picture has more points than this from side to side.
const LEAST: i32 = 96;
/// So many of them are kept for good.
const FIRST: usize = 4;
/// Nothing kept is larger.
const LARGE: u32 = 1280;

type Packed = Vec<(Url, Vec<u8>)>;
/// What a picture is of, and the page it is from.
pub(in crate::shell) type Named = (String, Option<String>, RgbaImage);
pub(in crate::shell) type Seen = Vec<(Url, Ready)>;

enum Pictures {
    /// As they were drawn, until they are packed.
    Drawn(Vec<(Url, Ready)>),
    Packed(Arc<Packed>),
}

struct Kept {
    row: Row,
    pictures: Pictures,
}

#[derive(Default)]
pub(in crate::shell) struct Found(indexmap::IndexMap<CardId, Kept>);

/// How a picture is called that was kept from before.
const AGAIN: &str = "kept";

/// The first pictures of a search, to be there once the app was closed.
pub(in crate::shell) fn to_keep(
    subject: &Subject,
    pictures: Vec<(Url, Ready)>,
) -> Option<impl FnOnce() -> Vec<Named> + Send + 'static> {
    // What was kept already is not made smaller once more.
    if pictures
        .iter()
        .any(|(url, _)| url.fragment() == Some(AGAIN))
    {
        return None;
    }
    let named = |(url, ready): (Url, Ready)| {
        let shown = subject.shown().iter().find(|shown| shown.picture == url);
        let item = || {
            let records = subject.hits().iter().flat_map(zephium_search::Hit::records);
            let mut items = records.map(|record| &record.item);
            items.find(|item| item.picture.as_ref().is_some_and(|p| p.url == url))
        };
        let (name, page) = match shown {
            Some(shown) => (shown.name.clone(), shown.of.clone()),
            None => match item() {
                Some(item) => (item.title.clone(), Some(item.url.clone())),
                None => Default::default(),
            },
        };
        // One whose address isn't known is found again by its title.
        let page = page.map(|page| match zephium_search::is_hidden(&page) {
            true => String::new(),
            false => page.into(),
        });
        (name, page, ready)
    };
    let pictures = pictures.into_iter();
    let pictures = pictures.filter(|(_, ready)| shows(&ready.shared()));
    let all: Vec<_> = pictures.take(FIRST).map(named).collect();
    let drawn =
        |(name, page, ready): (String, _, Ready)| Some((name, page, as_seen(ready.image())?));
    (!all.is_empty()).then_some(move || all.into_iter().filter_map(drawn).collect())
}

/// What was seen of the pages of an older search, as much as is kept of them,
/// and the first pictures it showed.
pub(in crate::shell) fn seen(
    subject: &Subject,
    pictures: Vec<(Url, image::RgbaImage)>,
    first: Vec<Named>,
) -> Option<(Arc<Subject>, Seen)> {
    let pictures = pictures.into_iter();
    let pictures = pictures.filter(|(_, picture)| !crate::media::blank(picture));
    let pictures: HashMap<Url, (Url, [u32; 2], Ready)> = pictures
        .map(|(page, picture)| {
            // The picture goes by the page, as nothing else has its address.
            let mut own = page.clone();
            own.set_fragment(Some("seen"));
            let size = [picture.width(), picture.height()];
            let picture = Ready::new(Arc::new(crate::media::render(picture)));
            (page, (own, size, picture))
        })
        .collect();
    // Each goes by an address of its own, and nothing lies there.
    let first = first.into_iter().enumerate().filter_map(|(n, first)| {
        let (name, page, picture) = first;
        let mut own = Url::parse("https://kept.invalid/").ok()?;
        own.query_pairs_mut()
            .append_pair("of", &subject.request().query)
            .append_pair("n", &n.to_string());
        own.set_fragment(Some(AGAIN));
        let titled = |name: &str| {
            let mut hits = subject.hits().iter().map(|hit| &hit.first.item);
            hits.find(|item| item.title == name)
        };
        let of = page.map(|page| match Url::parse(&page) {
            Ok(page) => page,
            Err(_) => titled(&name).map_or_else(|| own.clone(), |item| item.url.clone()),
        });
        let shown = zephium_search::Shown {
            name,
            picture: own.clone(),
            of,
        };
        let picture = Ready::new(Arc::new(crate::media::render(picture)));
        Some((shown, (own, picture)))
    });
    let (shown, first): (Vec<_>, Vec<_>) = first.unzip();
    if pictures.is_empty() && shown.is_empty() {
        return None;
    }
    let mut subject = subject.clone();
    subject.show_kept(shown);
    subject.show_seen(|page| {
        let (url, [width, height], _) = pictures.get(page)?;
        Some(zephium_search::Picture {
            url: url.clone(),
            width: Some(*width),
            height: Some(*height),
            shape: None,
        })
    });
    let pictures = pictures.into_values().map(|(url, _, ready)| (url, ready));
    Some((
        Arc::new(subject),
        first.into_iter().chain(pictures).collect(),
    ))
}

/// A search as it is shown again.
pub(in crate::shell) struct Back {
    row: Row,
    pictures: Pictures,
}

impl Back {
    pub fn stored(row: Row) -> Self {
        Self {
            row,
            pictures: Pictures::Drawn(Vec::new()),
        }
    }
}

impl Found {
    /// Keeps it, and says what is to be packed away from the interface.
    pub fn keep(&mut self, card: CardId, lent: Lent) -> Vec<(Url, Ready)> {
        let (row, pictures) = lent.parts();
        while self.0.len() >= KEPT {
            self.0.shift_remove_index(0);
        }
        let kept = Kept {
            row,
            pictures: Pictures::Drawn(pictures.clone()),
        };
        self.0.shift_remove(&card);
        self.0.insert(card, kept);
        pictures
    }

    pub fn packed(&mut self, card: CardId, packed: Packed) {
        if let Some(kept) = self.0.get_mut(&card) {
            kept.pictures = Pictures::Packed(Arc::new(packed));
        }
    }

    pub fn back(&self, card: CardId) -> Option<Back> {
        let kept = self.0.get(&card)?;
        Some(Back {
            row: kept.row.lent(),
            pictures: match &kept.pictures {
                Pictures::Drawn(all) => Pictures::Drawn(all.clone()),
                Pictures::Packed(all) => Pictures::Packed(all.clone()),
            },
        })
    }

    /// The search as it was, to stand beside another one.
    pub fn row(&self, card: CardId) -> Option<Row> {
        Some(self.0.get(&card)?.row.lent())
    }

    /// The pictures it showed first.
    pub fn first(&self, card: CardId, count: usize) -> First {
        let Some(kept) = self.0.get(&card) else {
            return First::Drawn(Vec::new());
        };
        match &kept.pictures {
            Pictures::Drawn(all) => {
                let all = all.iter().map(|(_, ready)| ready.shared());
                First::Drawn(all.filter(shows).take(count).collect())
            }
            Pictures::Packed(all) => First::Packed(all.clone(), count),
        }
    }

    pub fn forget(&mut self, card: CardId) {
        self.0.shift_remove(&card);
    }
}

/// A site's mark is no picture of anything.
pub(super) fn shows(image: &Arc<RenderImage>) -> bool {
    let size = image.size(0);
    size.width.0.min(size.height.0) >= LEAST
}

/// How many of them are more than a site's mark.
#[cfg(all(debug_assertions, feature = "check-app"))]
pub(in crate::shell) fn how_many_show(pictures: &[(Url, Ready)]) -> usize {
    let all = pictures.iter().filter(|(_, ready)| shows(&ready.shared()));
    all.count()
}

/// The first pictures of a search, for a cover.
pub(in crate::shell) enum First {
    Drawn(Vec<Arc<RenderImage>>),
    Packed(Arc<Packed>, usize),
}

/// Not for the interface either.
pub(in crate::shell) fn unpacked(first: First, side: u32) -> Vec<Arc<RenderImage>> {
    match first {
        First::Drawn(all) => all,
        First::Packed(all, count) => {
            let drawn = all.iter();
            let drawn = drawn.filter_map(|(_, bytes)| crate::media::decode(bytes, side));
            drawn.map(Arc::new).filter(shows).take(count).collect()
        }
    }
}

/// Not for the interface: it takes a few milliseconds for each.
pub(in crate::shell) fn pack(pictures: Vec<(Url, Ready)>) -> Packed {
    let packed = |(url, ready): (Url, Ready)| Some((url, pack_one(ready.image())?));
    pictures.into_iter().filter_map(packed).collect()
}

fn as_seen(image: &RenderImage) -> Option<RgbaImage> {
    let size = image.size(0);
    let (drawn, _) = image.as_bytes(0)?.as_chunks::<4>();
    let rgba = drawn.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]);
    RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba.collect())
}

fn pack_one(image: &RenderImage) -> Option<Vec<u8>> {
    let size = image.size(0);
    let (wide, high) = (size.width.0 as u32, size.height.0 as u32);
    let (drawn, _) = image.as_bytes(0)?.as_chunks::<4>();
    let mut out = Vec::new();
    // What is drawn begins with blue.
    if drawn.iter().any(|pixel| pixel[3] < 255) {
        let rgba = drawn.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]);
        let image = RgbaImage::from_raw(wide, high, rgba.collect())?;
        let mut to = std::io::Cursor::new(&mut out);
        image.write_to(&mut to, ImageFormat::Png).ok()?;
    } else {
        let rgb: Vec<u8> = drawn.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let mut to = JpegEncoder::new_with_quality(&mut out, QUALITY);
        to.encode(&rgb, wide, high, ExtendedColorType::Rgb8).ok()?;
    }
    Some(out)
}

fn unpack(packed: &Packed) -> Vec<(Url, Ready)> {
    let ready = |(url, bytes): &(Url, Vec<u8>)| {
        let image = crate::media::decode(bytes, LARGE)?;
        Some((url.clone(), Ready::new(Arc::new(image))))
    };
    packed.iter().filter_map(ready).collect()
}

impl SearchLayer {
    /// Shows it again as it was left, with all its pictures.
    pub(in crate::shell) fn show_again(
        &mut self,
        back: Back,
        run: bool,
        room: Point,
        cx: &mut Context<Self>,
    ) {
        self.show(back.row, run, room, cx);
        let card = self.card();
        match back.pictures {
            Pictures::Drawn(pictures) => self.take_back(pictures, cx),
            Pictures::Packed(packed) => {
                let reads = tokio::task::spawn_blocking(move || unpack(&packed));
                self.unpacks = Some(cx.spawn(async move |this, cx| {
                    let Ok(pictures) = reads.await else { return };
                    let _ = this.update(cx, |this, cx| {
                        if this.card() == card {
                            this.take_back(pictures, cx);
                        }
                    });
                }));
            }
        }
    }

    /// What it is called, once it is there.
    pub(in crate::shell) fn called(&self) -> Option<SharedString> {
        Some(self.now.as_ref()?.row.name())
    }

    /// It is there with nothing but names.
    pub(in crate::shell) fn is_bare(&self) -> bool {
        !self.reading() && self.lend().is_some_and(|lent| lent.parts().1.is_empty())
    }

    fn take_back(&mut self, pictures: Vec<(Url, Ready)>, cx: &mut Context<Self>) {
        for (url, ready) in pictures {
            self.reads.lend(url, ready, cx);
        }
        self.lay(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::search::tests::{found, KETTLES};

    #[test]
    fn what_it_showed_first_is_there_after_the_app_was_closed() -> anyhow::Result<()> {
        crate::shell::bench::run(|_| {
            let subject = found("descale a kettle", KETTLES)?;
            let page = subject.hits()[0].first.item.clone();
            let picture = |side| RgbaImage::from_pixel(side, side, [200, 40, 10, 255].into());
            let first: Vec<Named> = vec![
                ("A kettle".into(), None, picture(200)),
                // Its address isn't known, and its title is.
                (page.title.clone(), Some(String::new()), picture(120)),
                ("Nobody knows".into(), Some(String::new()), picture(120)),
            ];
            assert!(seen(&subject, Vec::new(), Vec::new()).is_none());
            let (back, pictures) = seen(&subject, Vec::new(), first).expect("they are there");
            assert_eq!(pictures.len(), 3);
            let of: Vec<_> = back.shown().iter().map(|s| s.of.clone()).collect();
            assert_eq!(of[..2], [None, Some(page.url)]);
            assert!(of[2]
                .as_ref()
                .is_some_and(|of| of.host_str() == Some("kept.invalid")));
            // They are not made smaller each time they are looked at.
            assert!(to_keep(&back, pictures.clone()).is_none());
            // Too small to show anything, a site's mark is not among them.
            let new = |url: &str, side| {
                let picture = Ready::new(Arc::new(crate::media::render(picture(side))));
                (Url::parse(url).unwrap(), picture)
            };
            let all = vec![
                new("https://a.example/mark", 32),
                new("https://a.example/1", 300),
            ];
            let kept = to_keep(&subject, all).expect("one is large enough")();
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].2.get_pixel(0, 0).0, [200, 40, 10, 255]);
            Ok(())
        })
    }
}
