//! Icons, as the shell draws them.

use windows::core::{Interface as _, HSTRING};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO, SIIGBF_ICONONLY, SIIGBF_SCALEUP,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

use super::{item, Com};
use crate::Picture;

/// Pixels as they come from the system, top row first.
struct Pixels {
    width: usize,
    height: usize,
    bgra: Vec<u8>,
}

impl Pixels {
    fn points(&self) -> &[[u8; 4]] {
        self.bgra.as_chunks().0
    }

    fn points_mut(&mut self) -> &mut [[u8; 4]] {
        self.bgra.as_chunks_mut().0
    }

    fn bare(&self) -> bool {
        self.points().iter().all(|p| p[3] == 0)
    }
}

pub fn icon(path: &str, side: u32) -> Option<Picture> {
    if !(1..=512).contains(&side) {
        return None;
    }
    let _com = Com::enter();
    let factory: IShellItemImageFactory = item(path)?.cast().ok()?;
    let size = SIZE {
        cx: side as i32,
        cy: side as i32,
    };
    // SAFETY: the bitmap that comes back is ours, and is deleted below.
    let bitmap = unsafe { factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_SCALEUP) }.ok()?;
    let pixels = pixels(bitmap);
    delete(bitmap);
    let mut pixels = pixels?;
    // The shell gives colours already multiplied, but not every maker of
    // icons does, and some give no cover at all.
    if pixels.bare() {
        pixels.points_mut().iter_mut().for_each(|p| p[3] = 255);
    } else if pixels
        .points()
        .iter()
        .any(|p| p[..3].iter().any(|c| *c > p[3]))
    {
        multiply(&mut pixels);
    }
    Some(sized(&pixels, side))
}

pub fn icon_of_kind(ending: &str, folder: bool, side: u32) -> Option<Picture> {
    if !(1..=512).contains(&side) {
        return None;
    }
    let _com = Com::enter();
    let ending = if ending.contains(['\\', '/', ':', '\0']) {
        ""
    } else {
        ending
    };
    let (name, kind) = if folder {
        ("folder".to_owned(), FILE_ATTRIBUTE_DIRECTORY)
    } else {
        (format!("file.{ending}"), FILE_ATTRIBUTE_NORMAL)
    };
    let mut info = SHFILEINFOW::default();
    // SAFETY: the name and the answer live through the call, the size is that
    // of the answer, and no file is looked at.
    let found = unsafe {
        SHGetFileInfoW(
            &HSTRING::from(name),
            kind,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if found == 0 {
        return None;
    }
    let large = side > 48;
    let mut pixels = large.then(|| listed(SHIL_JUMBO, info.iIcon)).flatten();
    // A kind without a large icon lies small in a corner of the large one.
    let small = |p: &Pixels| {
        let beyond = |i: usize| i % p.width >= p.width / 4 || i / p.width >= p.height / 4;
        p.points()
            .iter()
            .enumerate()
            .all(|(i, point)| point[3] == 0 || !beyond(i))
    };
    if pixels.as_ref().is_none_or(small) {
        pixels = listed(SHIL_EXTRALARGE, info.iIcon);
    }
    Some(sized(&pixels?, side))
}

/// An icon from the system's list of them.
fn listed(list: u32, index: i32) -> Option<Pixels> {
    // SAFETY: the list is asked for as the interface it is, and the icon taken
    // from it is destroyed after it was read.
    unsafe {
        let list: IImageList = SHGetImageList(list as i32).ok()?;
        let icon = list.GetIcon(index, ILD_TRANSPARENT.0).ok()?;
        let pixels = of_icon(icon);
        let _ = DestroyIcon(icon);
        pixels
    }
}

fn of_icon(icon: HICON) -> Option<Pixels> {
    let mut parts = ICONINFO::default();
    // SAFETY: the answer lives through the call; its two bitmaps are ours.
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    let colour = pixels(parts.hbmColor);
    let mask = pixels(parts.hbmMask);
    delete(parts.hbmColor);
    delete(parts.hbmMask);
    let mut colour = colour?;
    // Old icons say what is covered only in their mask: black is the icon.
    if colour.bare() {
        let mask = mask?;
        for (point, hole) in colour.points_mut().iter_mut().zip(mask.points()) {
            point[3] = if hole[0] == 0 { 255 } else { 0 };
        }
    }
    multiply(&mut colour);
    Some(colour)
}

fn delete(bitmap: HBITMAP) {
    if !bitmap.is_invalid() {
        // SAFETY: a bitmap that was given to us, deleted once.
        let _ = unsafe { DeleteObject(bitmap.into()) };
    }
}

fn pixels(bitmap: HBITMAP) -> Option<Pixels> {
    let mut shape = BITMAP::default();
    // SAFETY: the answer is as large as is said.
    let got = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut shape).cast()),
        )
    };
    let (width, height) = (shape.bmWidth, shape.bmHeight);
    if got == 0 || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    let mut ask = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Less than nothing: the top row first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: the bytes are exactly as many as the asked shape needs, four a
    // point, and the device context is ours.
    let rows = unsafe {
        let context = CreateCompatibleDC(None);
        let rows = GetDIBits(
            context,
            bitmap,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut ask,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(context);
        rows
    };
    (rows == height).then_some(Pixels {
        width: width as usize,
        height: height as usize,
        bgra,
    })
}

fn multiply(pixels: &mut Pixels) {
    for point in pixels.points_mut() {
        let cover = u16::from(point[3]);
        for colour in &mut point[..3] {
            *colour = ((u16::from(*colour) * cover + 127) / 255) as u8;
        }
    }
}

/// The picture at the asked size: each point is the mean of what it covers.
fn sized(from: &Pixels, side: u32) -> Picture {
    let edge = side as usize;
    let span = |at: usize, length: usize| {
        let start = at * length / edge;
        start..((at + 1) * length / edge).max(start + 1)
    };
    let mut bgra = Vec::with_capacity(edge * edge * 4);
    for y in 0..edge {
        for x in 0..edge {
            let mut sum = [0u32; 4];
            let mut count = 0;
            for row in span(y, from.height) {
                for column in span(x, from.width) {
                    let at = (row * from.width + column) * 4;
                    for (sum, part) in sum.iter_mut().zip(&from.bgra[at..at + 4]) {
                        *sum += u32::from(*part);
                    }
                    count += 1;
                }
            }
            bgra.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    Picture { side, bgra }
}
