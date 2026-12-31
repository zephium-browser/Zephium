use std::{fs, path::PathBuf, sync::Mutex, time::Duration, time::SystemTime};

use zephium_public_fetch::RouteSource;

use crate::{
    frame::Frame,
    tiles::{Net, Tiles},
    Atlas, Drawn, Inks, NameKind,
};

const DARK: Inks = Inks {
    land: [20, 20, 20, 255],
    water: [22, 34, 46, 255],
    green: [23, 28, 23, 255],
    built: [27, 27, 27, 255],
    road: [38, 38, 39, 255],
    main_road: [47, 47, 49, 255],
    rail: [50, 50, 52, 255],
    edge: [64, 64, 68, 255],
};

const LIGHT: Inks = Inks {
    land: [244, 242, 237, 255],
    water: [197, 213, 224, 255],
    green: [228, 233, 217, 255],
    built: [234, 231, 224, 255],
    road: [255, 255, 255, 255],
    main_road: [255, 255, 255, 255],
    rail: [205, 201, 193, 255],
    edge: [176, 170, 160, 255],
};

/// The middles of the two recorded tiles.
const PORTO: (f64, f64) = (41.13730, -8.60229);
const POLAND: (f64, f64) = (52.48278, 16.875);

const SOURCE: &str = r#"{"tiles":["https://tiles.openfreemap.org/planet/1/{z}/{x}/{y}.pbf"]}"#;

#[derive(Default)]
pub(crate) struct Recorded {
    answers: Vec<(String, Vec<u8>)>,
    asked: Mutex<Vec<String>>,
}

impl Recorded {
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        self.asked.lock().unwrap().push(url.to_owned());
        self.answers
            .iter()
            .find(|(of, _)| url.ends_with(of))
            .map(|(_, body)| body.clone())
    }
}

fn porto_tile() -> Vec<u8> {
    include_bytes!("../tests/data/porto-14-7800-6134.pbf.gz").to_vec()
}

fn poland_tile() -> Vec<u8> {
    include_bytes!("../tests/data/poland-5-17-10.pbf.gz").to_vec()
}

fn atlas(answers: Vec<(&str, Vec<u8>)>, folder: Option<PathBuf>) -> Atlas {
    let answers = answers
        .into_iter()
        .map(|(url, body)| (url.to_owned(), body))
        .collect();
    let net = Net::Recorded(Recorded {
        answers,
        asked: Mutex::default(),
    });
    Atlas {
        tiles: Tiles::new(net, folder),
    }
}

fn recorded() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("/planet", SOURCE.as_bytes().to_vec()),
        ("/14/7800/6134.pbf", porto_tile()),
        ("/5/17/10.pbf", poland_tile()),
    ]
}

fn asked(atlas: &Atlas) -> usize {
    match &atlas.tiles.net {
        Net::Recorded(recorded) => recorded.asked.lock().unwrap().len(),
        Net::Live { .. } => 0,
    }
}

/// A folder of one test, emptied when it is done with.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("zephium-atlas-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn colour(drawn: &Drawn, at: (f32, f32), scale: f32) -> [u8; 4] {
    let (x, y) = ((at.0 * scale) as usize, (at.1 * scale) as usize);
    let start = (y * drawn.wide as usize + x) * 4;
    drawn.rgba[start..start + 4].try_into().unwrap()
}

fn pixels(drawn: &Drawn) -> &[[u8; 4]] {
    drawn.rgba.as_chunks().0
}

fn texts(drawn: &Drawn, kind: NameKind) -> Vec<&str> {
    drawn
        .names
        .iter()
        .filter(|name| name.kind == kind)
        .map(|name| name.text.as_str())
        .collect()
}

#[test]
fn a_view_holds_its_places_and_stays_between_a_square_and_a_country() {
    let places = [(41.1466, -8.6149), (41.1396, -8.6094)];
    let frame = Frame::around(&places, 520.0, 400.0, 40.0);
    for place in places {
        let (x, y) = frame.place(place);
        assert!((39.0..=481.0).contains(&x) && (39.0..=361.0).contains(&y));
    }

    // One place alone still has some 1.2 km around it.
    let alone = Frame::around(&places[..1], 520.0, 400.0, 0.0);
    let (x, y) = alone.place(places[0]);
    assert!((x - 260.0).abs() < 0.5 && (y - 200.0).abs() < 0.5);
    let bounds = alone.bounds();
    let metres = (bounds.north - bounds.south) * 111_200.0;
    assert!((1150.0..1250.0).contains(&metres), "{metres}");

    // Warsaw to Porto fits; half the world does not, and is cut about its middle.
    let far = [(52.23, 21.01), (41.15, -8.61)];
    let across = Frame::around(&far, 520.0, 400.0, 30.0);
    assert!(far
        .iter()
        .all(|&p| across.place(p).0 > 0.0 && across.place(p).0 < 520.0));
    let wider = Frame::around(&[(35.0, 139.0), (40.0, -74.0)], 520.0, 400.0, 30.0);
    assert!(wider.bounds().east - wider.bounds().west < 100.0);

    // Over the date line by the short way.
    let line = Frame::around(&[(0.0, 179.999), (0.0, -179.999)], 400.0, 400.0, 0.0);
    assert!((line.place((0.0, 179.999)).0 - line.place((0.0, -179.999)).0).abs() < 100.0);
    for frame in [&frame, &across, &wider, &line] {
        assert!(frame.tiles().len() <= 9);
    }

    // Nonsense makes a view all the same.
    let none = Frame::around(&[(f64::NAN, 0.0)], f32::NAN, -3.0, 9000.0);
    assert!(!none.tiles().is_empty());
    assert_eq!((none.wide(), none.high()), (16.0, 16.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_river_city_is_painted_and_named_from_kept_tiles() {
    let folder = Folder::new("porto");
    let atlas = atlas(recorded(), Some(folder.0.clone()));
    let frame = Frame::around(&[PORTO], 400.0, 320.0, 0.0);
    let drawn = atlas.draw(&frame, &DARK, 2.0).await.unwrap();
    assert_eq!((drawn.wide, drawn.high), (800, 640));
    assert_eq!(drawn.rgba.len(), 800 * 640 * 4);
    // The middle of the Douro below the bridge.
    assert_eq!(
        colour(&drawn, frame.place((41.14120, -8.60230)), 2.0),
        DARK.water
    );
    let inks = |ink: [u8; 4]| pixels(&drawn).iter().filter(|p| **p == ink).count();
    assert!(inks(DARK.land) > 100_000 && inks(DARK.road) > 1_000);
    assert!(
        texts(&drawn, NameKind::Water).contains(&"Rio Douro"),
        "{:?}",
        drawn.names
    );
    assert!(
        !texts(&drawn, NameKind::Quarter).is_empty(),
        "{:?}",
        drawn.names
    );
    for (at, name) in drawn.names.iter().enumerate() {
        for other in &drawn.names[at + 1..] {
            assert!((name.at.0 - other.at.0).hypot(name.at.1 - other.at.1) >= 70.0);
        }
    }

    // The tile is kept: the source and it were asked for once.
    assert!(atlas.draw(&frame, &LIGHT, 1.0).await.is_some());
    assert_eq!(asked(&atlas), 2);
    let offline = self::atlas(Vec::new(), Some(folder.0.clone()));
    assert!(offline.draw(&frame, &DARK, 1.0).await.is_some());
    assert_eq!(asked(&offline), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_country_has_its_borders_and_cities() {
    let atlas = atlas(recorded(), None);
    let frame = Frame::around(&[(50.0, 13.0), (54.6, 21.5)], 360.0, 320.0, 0.0);
    let drawn = atlas.draw(&frame, &LIGHT, 2.0).await.unwrap();
    let towns = texts(&drawn, NameKind::Town);
    assert!(towns.contains(&"Łódź"), "{towns:?}");
    assert!(drawn.names.len() <= 10);
    // The sea north of the coast, and land in the middle.
    assert_eq!(colour(&drawn, frame.place((54.9, 15.5)), 2.0), LIGHT.water);
    assert!(pixels(&drawn).iter().filter(|p| **p == LIGHT.land).count() > 100_000);
    assert!(atlas
        .draw(&Frame::around(&[POLAND], 100.0, 100.0, 0.0), &LIGHT, 0.0)
        .await
        .is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_had_or_read_draws_nothing() {
    let frame = Frame::around(&[PORTO], 400.0, 320.0, 0.0);
    // No tile, an address on another host, a tile cut short, and rubbish.
    let other = br#"{"tiles":["https://elsewhere.example/{z}/{x}/{y}.pbf"]}"#;
    let plain = crate::tiles::unpack(&porto_tile()).unwrap();
    for answers in [
        vec![("/planet", SOURCE.as_bytes().to_vec())],
        vec![("/planet", other.to_vec()), ("/6134.pbf", porto_tile())],
        vec![
            ("/planet", SOURCE.into()),
            ("/6134.pbf", plain[..plain.len() / 2 + 1].to_vec()),
        ],
        vec![
            ("/planet", SOURCE.into()),
            ("/6134.pbf", vec![0x1a, 0xff, 0xff, 0xff, 0x7f]),
        ],
    ] {
        assert!(atlas(answers, None)
            .draw(&frame, &DARK, 1.0)
            .await
            .is_none());
    }
    // Damaged bytes are refused or read, and never more than that.
    for at in (0..plain.len()).step_by(211) {
        let mut damaged = plain.clone();
        damaged[at] ^= 0xa5;
        let _ = crate::mvt::read(&damaged);
        let _ = crate::mvt::read(&plain[..at]);
    }
    // A ring that claims more points than there are bytes.
    let feature = [0x18, 3, 0x22, 5, 0xfa, 0xff, 0xff, 0xff, 0x0f];
    let mut layer = vec![0x0a, 5, b'w', b'a', b't', b'e', b'r', 0x12, 9];
    layer.extend(feature);
    let mut tile = vec![0x1a, layer.len() as u8];
    tile.extend(layer);
    assert!(crate::mvt::read(&tile).is_none());
}

#[test]
fn old_tiles_and_the_oldest_beyond_the_limit_leave_the_folder() {
    let folder = Folder::new("prune");
    let day = Duration::from_secs(24 * 60 * 60);
    for (name, size, days) in [
        ("1-0-0.tile", 30_000_000, 2),
        ("1-0-1.tile", 30_000_000, 1),
        ("1-1-0.tile", 1_000_000, 0),
        ("1-1-1.tile", 10, 31),
        ("notes.txt", 10, 90),
    ] {
        let file = fs::File::create(folder.0.join(name)).unwrap();
        file.set_len(size).unwrap();
        file.set_modified(SystemTime::now() - day * days).unwrap();
    }
    let tiles = Tiles::new(Net::Recorded(Recorded::default()), Some(folder.0.clone()));
    tiles.prune();
    let mut left: Vec<String> = fs::read_dir(&folder.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["1-0-1.tile", "1-1-0.tile", "notes.txt"]);
}

/// Draws real views from the real tiles and writes them as pictures into the
/// folder `ATLAS_OUT`, with a dot where each asked place is.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn pictures() {
    let out = PathBuf::from(std::env::var_os("ATLAS_OUT").expect("ATLAS_OUT"));
    fs::create_dir_all(&out).unwrap();
    let routes = RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let atlas = Atlas::new(routes, Some(out.join("tiles")));
    let views: [(&str, &[(f64, f64)]); 4] = [
        (
            "porto",
            &[
                (41.141016, -8.615740),
                (41.146947, -8.614722),
                (41.145667, -8.614583),
                (41.139863, -8.609336),
                (41.142800, -8.611300),
                (41.140600, -8.611200),
            ],
        ),
        (
            "krakow",
            &[
                (50.0616, 19.9373),
                (50.0540, 19.9354),
                (50.0515, 19.9449),
                (50.0647, 19.9450),
            ],
        ),
        ("warsaw-porto", &[(52.2297, 21.0122), (41.1496, -8.6110)]),
        (
            "poland",
            &[
                (54.35, 18.65),
                (50.06, 19.94),
                (52.41, 16.93),
                (52.23, 21.01),
            ],
        ),
    ];
    for (name, places) in views {
        let frame = Frame::around(places, 520.0, 400.0, 44.0);
        let started = std::time::Instant::now();
        let first = atlas.draw(&frame, &DARK, 2.0).await;
        let fetched = started.elapsed();
        assert!(first.is_some(), "{name}");
        for (look, inks, dot) in [
            ("dark", DARK, [236, 236, 236]),
            ("light", LIGHT, [36, 36, 36]),
        ] {
            let started = std::time::Instant::now();
            let drawn = atlas.draw(&frame, &inks, 2.0).await.unwrap();
            println!(
                "{name} {look}: zoom {:.1}, {} tiles, first {fetched:?}, kept {:?}",
                frame.zoom(),
                frame.tiles().len(),
                started.elapsed()
            );
            for name in &drawn.names {
                println!(
                    "    {:?} {:.0},{:.0} {}",
                    name.kind, name.at.0, name.at.1, name.text
                );
            }
            let size = tiny_skia::IntSize::from_wh(drawn.wide, drawn.high).unwrap();
            let mut picture = tiny_skia::Pixmap::from_vec(drawn.rgba, size).unwrap();
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(dot[0], dot[1], dot[2], 255);
            for &place in places {
                let (x, y) = frame.place(place);
                let dot = tiny_skia::PathBuilder::from_circle(x * 2.0, y * 2.0, 8.0).unwrap();
                picture.fill_path(
                    &dot,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
            picture
                .save_png(out.join(format!("{name}-{look}.png")))
                .unwrap();
        }
    }
}
