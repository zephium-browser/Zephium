//! Pictures made small, or kept as another kind of file, by the system's own
//! reader.

use windows::core::{Interface as _, GUID};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STATFLAG_NONAME, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::SHCreateMemStream;

use super::Com;

fn open(bytes: &[u8]) -> Option<(IWICImagingFactory, IWICBitmapFrameDecode, [u32; 2])> {
    // SAFETY: every argument lives through its call, and the stream keeps a
    // copy of the bytes.
    unsafe {
        let maker: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(bytes))?;
        let reader = maker
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = reader.GetFrame(0).ok()?;
        let mut sides = [0, 0];
        let [wide, high] = &mut sides;
        frame.GetSize(wide, high).ok()?;
        (sides[0] > 0 && sides[1] > 0).then_some((maker, frame, sides))
    }
}

/// A picture of more points than this is not decoded.
const MOST_POINTS: u64 = 128 << 20;

fn fit(sides: [u32; 2], side: u32) -> [u32; 2] {
    let longest = sides[0].max(sides[1]);
    if longest <= side {
        return sides;
    }
    sides.map(|own| (u64::from(own) * u64::from(side) / u64::from(longest)).max(1) as u32)
}

/// Its points, no side longer than `side`, four bytes each: blue, green, red
/// and how much of it covers. Also how wide and high these and the picture
/// itself are.
pub(super) fn points(bytes: &[u8], side: u32) -> Option<(Vec<u8>, [u32; 2], [u32; 2])> {
    let _com = Com::enter();
    let (maker, frame, sides) = open(bytes)?;
    if u64::from(sides[0]) * u64::from(sides[1]) > MOST_POINTS {
        return None;
    }
    let to @ [wide, high] = fit(sides, side);
    let row = wide.checked_mul(4)?;
    let mut points = vec![0u8; row.checked_mul(high)? as usize];
    // SAFETY: every argument lives through its call, and the points are as
    // many as the shape has.
    unsafe {
        let mut image: IWICBitmapSource = frame.cast().ok()?;
        if to != sides {
            let small = maker.CreateBitmapScaler().ok()?;
            let how = WICBitmapInterpolationModeFant;
            small.Initialize(&image, wide, high, how).ok()?;
            image = small.cast().ok()?;
        }
        let plain = as_kind(&maker, &image, &GUID_WICPixelFormat32bppBGRA)?;
        plain.CopyPixels(std::ptr::null(), row, &mut points).ok()?;
    }
    Some((points, to, sides))
}

fn as_kind(
    maker: &IWICImagingFactory,
    image: &IWICBitmapSource,
    kind: &GUID,
) -> Option<IWICBitmapSource> {
    // SAFETY: every argument lives through its call.
    unsafe {
        let other = maker.CreateFormatConverter().ok()?;
        let dither = WICBitmapDitherTypeNone;
        other
            .Initialize(image, kind, dither, None, 0., WICBitmapPaletteTypeCustom)
            .ok()?;
        other.cast().ok()
    }
}

fn packed(maker: &IWICImagingFactory, image: &IWICBitmapSource, kind: &GUID) -> Option<Vec<u8>> {
    // SAFETY: every argument lives through its call.
    unsafe {
        let out: IStream = SHCreateMemStream(None)?;
        let writer = maker.CreateEncoder(kind, std::ptr::null()).ok()?;
        writer.Initialize(&out, WICBitmapEncoderNoCache).ok()?;
        let mut page = None;
        writer
            .CreateNewFrame(&mut page, std::ptr::null_mut())
            .ok()?;
        let page = page?;
        page.Initialize(None).ok()?;
        page.WriteSource(image, std::ptr::null()).ok()?;
        page.Commit().ok()?;
        writer.Commit().ok()?;
        let mut told = Default::default();
        out.Stat(&mut told, STATFLAG_NONAME).ok()?;
        out.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut file = vec![0u8; usize::try_from(told.cbSize).ok()?];
        let mut read = 0;
        let room = u32::try_from(file.len()).ok()?;
        out.Read(file.as_mut_ptr().cast(), room, Some(&mut read))
            .ok()
            .ok()?;
        (read == room).then_some(file)
    }
}

/// A picture as a PNG, which every app reads, no side longer than `side`, and
/// how large it was.
pub fn convert(bytes: &[u8], side: Option<u32>) -> Option<(Vec<u8>, [u32; 2])> {
    let _com = Com::enter();
    let (maker, frame, sides) = open(bytes)?;
    // SAFETY: every argument lives through its call.
    unsafe {
        let mut image: IWICBitmapSource = frame.cast().ok()?;
        let to = side.map_or(sides, |side| fit(sides, side));
        if to != sides {
            let small = maker.CreateBitmapScaler().ok()?;
            let how = WICBitmapInterpolationModeFant;
            small.Initialize(&image, to[0], to[1], how).ok()?;
            image = small.cast().ok()?;
        }
        Some((packed(&maker, &image, &GUID_ContainerFormatPng)?, sides))
    }
}

/// A picture made small for showing: a PNG, or a JPEG where that is much the
/// smaller of the two and nothing shines through.
pub fn shrink(bytes: &[u8], side: u32) -> Option<(Vec<u8>, [u32; 2])> {
    let _com = Com::enter();
    let (points, [wide, high], sides) = points(bytes, side)?;
    // SAFETY: every argument lives through its call, and the points are as
    // many as the shape has; the bitmap keeps its own copy.
    unsafe {
        let maker: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let kind = &GUID_WICPixelFormat32bppBGRA;
        let small = maker
            .CreateBitmapFromMemory(wide, high, kind, wide * 4, &points)
            .ok()?;
        let small: IWICBitmapSource = small.cast().ok()?;
        let mut file = packed(&maker, &small, &GUID_ContainerFormatPng)?;
        if points
            .as_chunks::<4>()
            .0
            .iter()
            .all(|point| point[3] == 255)
        {
            let solid = as_kind(&maker, &small, &GUID_WICPixelFormat24bppBGR)?;
            let other = packed(&maker, &solid, &GUID_ContainerFormatJpeg);
            // Screens of text stay exact; photographs are a fraction as large.
            if let Some(other) = other.filter(|other| other.len() * 3 < file.len() * 2) {
                file = other;
            }
        }
        Some((file, sides))
    }
}

/// Every point written out, the lowest row first, behind the header older
/// apps want before it.
pub fn loose(bytes: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    let _com = Com::enter();
    let (maker, frame, [wide, high]) = open(bytes)?;
    let row = wide.checked_mul(4)?;
    let size = row.checked_mul(high)?;
    if size > 256 << 20 {
        return None;
    }
    let mut points = vec![0u8; size as usize];
    // SAFETY: every argument lives through its call, and the points are as
    // many as the shape has.
    unsafe {
        let plain = maker.CreateFormatConverter().ok()?;
        plain
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        plain.CopyPixels(std::ptr::null(), row, &mut points).ok()?;
    }
    let head = [
        size_of::<BITMAPINFOHEADER>() as u32,
        wide,
        high,
        1 | (32 << 16),
        0,
        size,
        0,
        0,
        0,
        0,
    ];
    let mut out = Vec::with_capacity(points.len() + size_of_val(&head));
    out.extend(head.iter().flat_map(|number| number.to_le_bytes()));
    for line in points.chunks_exact(row as usize).rev() {
        out.extend_from_slice(line);
    }
    Some(out)
}
