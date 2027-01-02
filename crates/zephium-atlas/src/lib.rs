//! A small map drawn by ourselves: the few vector tiles of a view are fetched
//! from OpenFreeMap and painted in the inks of whoever asks. No web view and no
//! map library. Nothing is written on the picture; the names worth writing come
//! back beside it. Whoever shows one shows [`CREDIT`] with it.

mod frame;
mod mvt;
mod names;
mod paint;
mod tiles;

#[cfg(test)]
mod tests;

use std::{path::PathBuf, time::Duration};

use zephium_public_fetch::RouteSource;

pub use frame::{Bounds, Frame};

/// What the data's licences ask to be shown with the map.
pub const CREDIT: &str = "OpenFreeMap © OpenMapTiles Data from OpenStreetMap";

const DEADLINE: Duration = Duration::from_secs(5);

/// The colours of a map, each as red, green, blue and alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inks {
    pub land: [u8; 4],
    pub water: [u8; 4],
    pub green: [u8; 4],
    pub built: [u8; 4],
    pub road: [u8; 4],
    pub main_road: [u8; 4],
    pub rail: [u8; 4],
    pub edge: [u8; 4],
}

/// A painted view.
#[derive(Clone, Debug)]
pub struct Drawn {
    /// The size of the picture in pixels.
    pub wide: u32,
    pub high: u32,
    /// Four bytes to a pixel, row after row, not premultiplied.
    pub rgba: Vec<u8>,
    /// The most important first.
    pub names: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub text: String,
    /// The middle of the name, in points from the top left corner.
    pub at: (f32, f32),
    pub kind: NameKind,
    /// For a street: how far the line of the text is turned from level, in
    /// degrees clockwise, between -90 and 90. Else 0.
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Town,
    Quarter,
    Water,
    Street,
    Park,
}

pub struct Atlas {
    tiles: tiles::Tiles,
}

impl Atlas {
    /// `folder` is where tiles are kept, at most 60 MB of them for 30 days;
    /// without one they are asked for every time.
    pub fn new(routes: RouteSource, folder: Option<PathBuf>) -> Self {
        Self {
            tiles: tiles::Tiles::new(tiles::Net::live(routes), folder),
        }
    }

    /// The picture of a view at `scale` pixels to a point, or None where its
    /// tiles cannot be had within a few seconds. Names come in `language`, a
    /// code like "pl", where the map has them in it, and else in Latin
    /// letters where it has those.
    pub async fn draw(
        &self,
        frame: &Frame,
        inks: &Inks,
        scale: f32,
        language: &str,
    ) -> Option<Drawn> {
        let (frame, inks) = (*frame, *inks);
        let language: String = language
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .take(3)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        tokio::time::timeout(DEADLINE, async {
            let tiles = self.tiles.all(&frame.tiles()).await?;
            tokio::task::spawn_blocking(move || render(&frame, &inks, scale, &language, &tiles))
                .await
                .ok()
                .flatten()
        })
        .await
        .ok()
        .flatten()
    }
}

fn render(
    frame: &Frame,
    inks: &Inks,
    scale: f32,
    language: &str,
    tiles: &[tiles::Fetched],
) -> Option<Drawn> {
    let mut read = Vec::with_capacity(tiles.len());
    for tile in tiles {
        read.push((tile.at, mvt::read(&tile.bytes, language)?));
    }
    let (wide, high, rgba) = paint::paint(frame, inks, scale, &read)?;
    Some(Drawn {
        wide,
        high,
        rgba,
        names: names::pick(frame, &read),
    })
}
