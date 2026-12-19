//! The icon a browser has on this computer, read from the installed app.
//! Nothing of the browser's own data is touched.
use zephium_import::Browser;

/// Enough for the largest place it is drawn at, on a fine screen.
const SIDE: u32 = 96;

/// A PNG, or nothing when the app isn't installed where the system knows it.
/// Reads files, so it belongs on a background thread.
pub fn app_icon(browser: Browser) -> Option<Vec<u8>> {
    read(browser)
}

#[cfg(target_os = "macos")]
fn read(browser: Browser) -> Option<Vec<u8>> {
    use objc2::{rc::autoreleasepool, AnyThread};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    let id = match browser {
        Browser::Arc => "company.thebrowser.Browser",
        Browser::Zen => "app.zen-browser.zen",
        Browser::Chrome => "com.google.Chrome",
        Browser::Safari => "com.apple.Safari",
        Browser::Brave => "com.brave.Browser",
        Browser::Helium => "net.imput.helium",
        Browser::Dia => "company.thebrowser.dia",
        Browser::Firefox => "org.mozilla.firefox",
        Browser::Edge => "com.microsoft.edgemac",
        Browser::Vivaldi => "com.vivaldi.Vivaldi",
        Browser::Opera => "com.operasoftware.Opera",
        Browser::OperaGx => "com.operasoftware.OperaGX",
        Browser::Comet => "ai.perplexity.comet",
        Browser::Chromium => "org.chromium.Chromium",
        Browser::Floorp => "org.mozilla.floorp",
        Browser::LibreWolf => "org.mozilla.librewolf",
        Browser::Waterfox => "net.waterfox.waterfox",
    };
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let app = workspace
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
            .and_then(|app| app.path())
            .or_else(|| {
                let path = format!("/Applications/{}.app", browser.name());
                std::path::Path::new(&path)
                    .is_dir()
                    .then(|| NSString::from_str(&path))
            })?;
        let icon = workspace.iconForFile(&app);
        let side = NSSize::new(f64::from(SIDE), f64::from(SIDE));
        icon.setSize(side);
        let mut room = NSRect::new(NSPoint::new(0., 0.), side);
        // SAFETY: the rectangle is valid for the call and no hints are given.
        let picture = unsafe { icon.CGImageForProposedRect_context_hints(&mut room, None, None) }?;
        let drawn = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &picture);
        // SAFETY: no properties are given, so none can have the wrong type.
        let png = unsafe {
            drawn.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        Some(png.to_vec())
    })
}

#[cfg(target_os = "windows")]
fn read(browser: Browser) -> Option<Vec<u8>> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    };
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };
    use windows::Win32::UI::Shell::SHDefExtractIconW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    let exe = match browser {
        Browser::Arc => "Arc.exe",
        Browser::Zen => "zen.exe",
        Browser::Chrome => "chrome.exe",
        Browser::Brave => "brave.exe",
        Browser::Firefox => "firefox.exe",
        Browser::Edge => "msedge.exe",
        Browser::Vivaldi => "vivaldi.exe",
        Browser::Opera | Browser::OperaGx => "opera.exe",
        Browser::Comet => "comet.exe",
        Browser::Floorp => "floorp.exe",
        Browser::LibreWolf => "librewolf.exe",
        Browser::Waterfox => "waterfox.exe",
        Browser::Safari | Browser::Helium | Browser::Dia | Browser::Chromium => return None,
    };
    let key = HSTRING::from(format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}"
    ));
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| {
            let mut path = [0u16; 1024];
            let mut size = std::mem::size_of_val(&path) as u32;
            // SAFETY: the buffer and its size in bytes belong together.
            let read = unsafe {
                RegGetValueW(
                    root,
                    &key,
                    w!(""),
                    RRF_RT_REG_SZ,
                    None,
                    Some(path.as_mut_ptr().cast()),
                    Some(&mut size),
                )
            };
            let end = path.iter().position(|c| *c == 0)?;
            (read == ERROR_SUCCESS && end > 0).then(|| String::from_utf16_lossy(&path[..end]))
        })?;
    let path = HSTRING::from(path.trim_matches('"'));
    let mut icon = HICON::default();
    // SAFETY: the one icon asked for is written here and destroyed below.
    unsafe { SHDefExtractIconW(&path, 0, 0, Some(&mut icon), None, SIDE) }
        .ok()
        .ok()?;
    if icon.is_invalid() {
        return None;
    }
    let mut parts = ICONINFO::default();
    let side = SIDE as i32;
    let mut pixels = vec![0u8; (SIDE * SIDE * 4) as usize];
    let mut form = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // Negative: the first line is the top one.
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the icon is valid, the pixels have room for the size asked for,
    // and all that was handed out is given back once.
    let lines = unsafe {
        let mut lines = 0;
        if GetIconInfo(icon, &mut parts).is_ok() {
            let screen = GetDC(None);
            lines = GetDIBits(
                screen,
                parts.hbmColor,
                0,
                SIDE,
                Some(pixels.as_mut_ptr().cast()),
                &mut form,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            let _ = DeleteObject(parts.hbmColor.into());
            let _ = DeleteObject(parts.hbmMask.into());
        }
        let _ = DestroyIcon(icon);
        lines
    };
    if lines != side || pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture = image::RgbaImage::from_raw(SIDE, SIDE, pixels)?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read(_: Browser) -> Option<Vec<u8>> {
    None
}
