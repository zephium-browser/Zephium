//! A reader of Mapbox vector tiles, only as much of them as is painted. What
//! comes in is from outside: every count is checked against what is there and
//! everything has a ceiling.

const MAX_LAYERS: usize = 64;
const MAX_FEATURES: usize = 200_000;
const MAX_POINTS: usize = 1_500_000;
const MAX_KEYS: usize = 8192;
const MAX_VALUES: usize = 200_000;
const MAX_TEXT: usize = 200;
const MAX_EXTENT: u64 = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Water,
    Waterway,
    Landcover,
    Landuse,
    Park,
    Building,
    Transportation,
    Boundary,
    Place,
    WaterName,
    TransportationName,
    /// Of the points of interest only parks and gardens are read.
    Poi,
}

impl Layer {
    fn named(name: &[u8]) -> Option<Self> {
        Some(match name {
            b"water" => Self::Water,
            b"waterway" => Self::Waterway,
            b"landcover" => Self::Landcover,
            b"landuse" => Self::Landuse,
            b"park" => Self::Park,
            b"building" => Self::Building,
            b"transportation" => Self::Transportation,
            b"boundary" => Self::Boundary,
            b"place" => Self::Place,
            b"water_name" => Self::WaterName,
            b"transportation_name" => Self::TransportationName,
            b"poi" => Self::Poi,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shape {
    #[default]
    Point,
    Line,
    Polygon,
}

/// A thing on a tile. Its points are in tile widths: the tile is 0 to 1, and
/// what hangs over its edge is a little outside.
#[derive(Debug, Default)]
pub(crate) struct Feature {
    pub shape: Shape,
    pub parts: Vec<Vec<(f32, f32)>>,
    pub class: String,
    pub subclass: String,
    /// In the asked language, else in Latin letters, else as written there.
    pub name: String,
    pub brunnel: String,
    pub rank: i64,
    pub admin_level: i64,
    /// A siding, a yard or the like.
    pub service: bool,
    pub maritime: bool,
    pub intermittent: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Tile {
    features: Vec<(Layer, Feature)>,
}

impl Tile {
    pub fn of(&self, layer: Layer) -> impl Iterator<Item = &Feature> {
        self.features
            .iter()
            .filter(move |(of, _)| *of == layer)
            .map(|(_, feature)| feature)
    }
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Value<'a> {
    fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Number(_) => None,
        }
    }

    fn number(&self) -> Option<u64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Bytes(_) => None,
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut number = 0;
        for (at, &byte) in self.0.iter().take(10).enumerate() {
            number |= u64::from(byte & 0x7f) << (7 * at);
            if byte < 0x80 {
                self.0 = &self.0[at + 1..];
                return Some(number);
            }
        }
        None
    }

    fn take(&mut self, count: u64) -> Option<&'a [u8]> {
        let count = usize::try_from(count).ok()?;
        let taken = self.0.get(..count)?;
        self.0 = &self.0[count..];
        Some(taken)
    }

    /// The next field and its number; None at the end, Some(None) where what
    /// is there cannot be read.
    fn field(&mut self) -> Option<Option<(u64, Value<'a>)>> {
        if self.0.is_empty() {
            return None;
        }
        Some(self.read_field())
    }

    fn read_field(&mut self) -> Option<(u64, Value<'a>)> {
        let key = self.varint()?;
        let value = match key & 7 {
            0 => Value::Number(self.varint()?),
            1 => Value::Number(u64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            2 => {
                let count = self.varint()?;
                Value::Bytes(self.take(count)?)
            }
            5 => Value::Number(u64::from(u32::from_le_bytes(
                self.take(4)?.try_into().ok()?,
            ))),
            _ => return None,
        };
        Some((key >> 3, value))
    }
}

/// What a tag may say, of what is read here.
#[derive(Clone, Copy)]
enum Said<'a> {
    Text(&'a str),
    Number(i64),
}

struct Budget<'a> {
    features: usize,
    points: usize,
    /// The key of the name in the asked language: "name:pl".
    asked: &'a [u8],
}

/// `language` is a code of two or three letters.
pub(crate) fn read(data: &[u8], language: &str) -> Option<Tile> {
    let mut tile = Tile::default();
    let asked = format!("name:{language}");
    let mut budget = Budget {
        features: MAX_FEATURES,
        points: MAX_POINTS,
        asked: asked.as_bytes(),
    };
    let mut layers = 0;
    let mut reader = Reader(data);
    while let Some(field) = reader.field() {
        let (number, value) = field?;
        if number != 3 {
            continue;
        }
        layers += 1;
        if layers > MAX_LAYERS {
            return None;
        }
        read_layer(value.bytes()?, &mut budget, &mut tile)?;
    }
    Some(tile)
}

fn read_layer(data: &[u8], budget: &mut Budget<'_>, tile: &mut Tile) -> Option<()> {
    let mut layer = None;
    let mut extent = 4096;
    let mut features = Vec::new();
    let mut keys = Vec::new();
    let mut values = Vec::new();
    let mut reader = Reader(data);
    while let Some(field) = reader.field() {
        let (number, value) = field?;
        match number {
            1 => layer = Layer::named(value.bytes()?),
            2 => features.push(value.bytes()?),
            3 => keys.push(value.bytes()?),
            4 => values.push(value.bytes()?),
            5 => extent = value.number()?,
            _ => {}
        }
        if keys.len() > MAX_KEYS || values.len() > MAX_VALUES || features.len() > MAX_FEATURES {
            return None;
        }
    }
    let Some(layer) = layer else {
        return Some(());
    };
    if extent == 0 || extent > MAX_EXTENT {
        return None;
    }
    let values = values.into_iter().map(said).collect::<Option<Vec<_>>>()?;
    for data in features {
        budget.features = budget.features.checked_sub(1)?;
        let feature = read_feature(data, layer, &keys, &values, extent as i64, budget)?;
        if !feature.parts.is_empty() {
            tile.features.push((layer, feature));
        }
    }
    Some(())
}

fn said(data: &[u8]) -> Option<Said<'_>> {
    let mut said = Said::Number(0);
    let mut reader = Reader(data);
    while let Some(field) = reader.field() {
        let (number, value) = field?;
        said = match number {
            1 => {
                let text = std::str::from_utf8(value.bytes()?).ok()?;
                Said::Text(if text.len() > MAX_TEXT { "" } else { text })
            }
            2 => Said::Number(f32::from_bits(u32::try_from(value.number()?).ok()?) as i64),
            3 => Said::Number(f64::from_bits(value.number()?) as i64),
            4 | 5 | 7 => Said::Number(value.number()? as i64),
            6 => Said::Number(zigzag(value.number()?)),
            _ => continue,
        };
    }
    Some(said)
}

fn zigzag(number: u64) -> i64 {
    (number >> 1) as i64 ^ -((number & 1) as i64)
}

fn read_feature(
    data: &[u8],
    layer: Layer,
    keys: &[&[u8]],
    values: &[Said<'_>],
    extent: i64,
    budget: &mut Budget<'_>,
) -> Option<Feature> {
    let mut feature = Feature::default();
    let mut tags: &[u8] = &[];
    let mut geometry: &[u8] = &[];
    let mut shape = 0;
    let mut reader = Reader(data);
    while let Some(field) = reader.field() {
        let (number, value) = field?;
        match number {
            2 => tags = value.bytes()?,
            3 => shape = value.number()?,
            4 => geometry = value.bytes()?,
            _ => {}
        }
    }
    feature.shape = match shape {
        1 => Shape::Point,
        2 => Shape::Line,
        3 => Shape::Polygon,
        _ => return Some(feature),
    };
    let mut tags = Reader(tags);
    // How good the name read so far is.
    let mut named = 0;
    while !tags.0.is_empty() {
        let key = keys.get(usize::try_from(tags.varint()?).ok()?)?;
        let value = *values.get(usize::try_from(tags.varint()?).ok()?)?;
        match (*key, value) {
            (b"class", Said::Text(text)) => feature.class = text.to_owned(),
            (b"subclass", Said::Text(text)) => feature.subclass = text.to_owned(),
            (key, Said::Text(text)) if !text.is_empty() => {
                let good = match key {
                    key if key == budget.asked => 5,
                    b"name:latin" => 4,
                    b"name_int" => 3,
                    b"name:en" => 2,
                    b"name" => 1,
                    _ => 0,
                };
                if good > named {
                    (feature.name, named) = (text.to_owned(), good);
                }
            }
            (b"brunnel", Said::Text(text)) => feature.brunnel = text.to_owned(),
            (b"service", Said::Text(text)) => feature.service = !text.is_empty(),
            (b"rank", Said::Number(number)) => feature.rank = number,
            (b"admin_level", Said::Number(number)) => feature.admin_level = number,
            (b"maritime", Said::Number(number)) => feature.maritime = number != 0,
            (b"intermittent", Said::Number(number)) => feature.intermittent = number != 0,
            _ => {}
        }
    }
    if layer == Layer::Poi && !matches!(feature.class.as_str(), "park" | "garden") {
        return Some(feature);
    }
    feature.parts = read_geometry(geometry, extent, budget)?;
    Some(feature)
}

fn read_geometry(data: &[u8], extent: i64, budget: &mut Budget) -> Option<Vec<Vec<(f32, f32)>>> {
    let mut parts: Vec<Vec<(f32, f32)>> = Vec::new();
    let (mut x, mut y) = (0i64, 0i64);
    let far = extent * 16;
    let mut reader = Reader(data);
    while !reader.0.is_empty() {
        let command = reader.varint()?;
        let count = command >> 3;
        match command & 7 {
            step @ (1 | 2) => {
                // Each point takes two numbers of at least a byte.
                if count > reader.0.len() as u64 / 2 {
                    return None;
                }
                for _ in 0..count {
                    x = x.saturating_add(zigzag(reader.varint()?)).clamp(-far, far);
                    y = y.saturating_add(zigzag(reader.varint()?)).clamp(-far, far);
                    budget.points = budget.points.checked_sub(1)?;
                    if step == 1 {
                        parts.push(Vec::new());
                    }
                    parts
                        .last_mut()?
                        .push((x as f32 / extent as f32, y as f32 / extent as f32));
                }
            }
            7 => {}
            _ => return None,
        }
    }
    Some(parts)
}
