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
/// Nothing kept is larger.
const LARGE: u32 = 1280;

type Packed = Vec<(Url, Vec<u8>)>;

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

    pub fn forget(&mut self, card: CardId) {
        self.0.shift_remove(&card);
    }
}

/// Not for the interface: it takes a few milliseconds for each.
pub(in crate::shell) fn pack(pictures: Vec<(Url, Ready)>) -> Packed {
    let packed = |(url, ready): (Url, Ready)| Some((url, pack_one(ready.image())?));
    pictures.into_iter().filter_map(packed).collect()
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

    fn take_back(&mut self, pictures: Vec<(Url, Ready)>, cx: &mut Context<Self>) {
        for (url, ready) in pictures {
            self.reads.lend(url, ready, cx);
        }
        self.lay(cx);
    }
}
