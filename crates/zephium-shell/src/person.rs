//! How this computer writes measures, clocks and dates, by what was chosen in
//! its own settings.

use zephium_search::{Home, Person};

/// Tells it to whatever is found from now on.
pub fn read() {
    let usual = Person::of(&sys_locale::get_locale().unwrap_or_default());
    system(usual).set();
    if let Some(home) = home() {
        home.set();
    }
}

/// The two letters of a country.
#[cfg(any(windows, target_os = "macos"))]
fn two(name: &str) -> Option<[u8; 2]> {
    name.as_bytes().try_into().ok()
}

#[cfg(target_os = "macos")]
fn system(usual: Person) -> Person {
    use objc2_foundation::{NSDateFormatter, NSLocale, NSString};

    let here = NSLocale::currentLocale();
    let told = |key: &str| {
        let value = here.objectForKey(&NSString::from_str(key))?;
        Some(value.downcast_ref::<NSString>()?.to_string())
    };
    let form = |parts: &str| {
        let parts = NSString::from_str(parts);
        NSDateFormatter::dateFormatFromTemplate_options_locale(&parts, 0, Some(&here))
            .map(|form| form.to_string())
    };
    let metric = here.usesMetricSystem();
    let measures = told("kCFLocaleMeasurementSystemKey");
    Person {
        fahrenheit: match told("kCFLocaleTemperatureUnitKey").as_deref() {
            Some("Celsius") => false,
            Some("Fahrenheit") => true,
            _ => !metric,
        },
        feet: !metric,
        miles: !metric || measures.as_deref() == Some("U.K."),
        twelve: form("j").map_or(usual.twelve, |form| form.contains('a')),
        month_first: form("dMMM").map_or(usual.month_first, |form| form.starts_with('M')),
        country: told("kCFLocaleCountryCodeKey").map_or(usual.country, |name| two(&name)),
    }
}

#[cfg(target_os = "macos")]
fn home() -> Option<Home> {
    use objc2::AnyThread;
    use objc2_foundation::{NSLocale, NSLocaleCountryCode, NSString};
    use std::collections::BTreeSet;

    let here = NSLocale::currentLocale();
    // SAFETY: A constant of the framework, there as long as the program is.
    let key = unsafe { NSLocaleCountryCode };
    let country = here.objectForKey(key)?.downcast::<NSString>().ok()?;
    let of = |name: &str| {
        NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(name))
    };
    let end = format!("_{country}");
    let (mut there, mut signs) = (BTreeSet::new(), BTreeSet::new());
    for name in NSLocale::availableLocaleIdentifiers() {
        if !name.to_string().ends_with(&end) {
            continue;
        }
        let locale = of(&name.to_string());
        there.extend(
            locale
                .localizedStringForCountryCode(&country)
                .map(|name| name.to_string()),
        );
        signs.insert(locale.currencySymbol().to_string());
    }
    let name = of("en").localizedStringForCountryCode(&country);
    Some(Home {
        country: country.to_string(),
        currency: here.currencyCode()?.to_string(),
        name: name.map(|name| name.to_string()).unwrap_or_default(),
        there: there.into_iter().collect(),
        signs: signs.into_iter().collect(),
    })
}

/// The country or region chosen in the settings, which is not a part of the
/// language there.
#[cfg(windows)]
fn region() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultGeoName(name: *mut u16, count: i32) -> i32;
    }
    let mut text = [0u16; 16];
    // SAFETY: the buffer lives through the call, which knows its length.
    let count = unsafe { GetUserDefaultGeoName(text.as_mut_ptr(), 16) };
    // The end of the text is counted as well.
    let count = usize::try_from(count).ok()?.checked_sub(1)?;
    String::from_utf16(text.get(..count)?).ok()
}

#[cfg(windows)]
fn home() -> Option<Home> {
    use std::collections::BTreeSet;

    type Each = unsafe extern "system" fn(*const u16, u32, isize) -> i32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetGeoInfoEx(place: *const u16, kind: u32, data: *mut u16, count: i32) -> i32;
        fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, count: i32) -> i32;
        fn EnumSystemLocalesEx(each: Each, which: u32, to: isize, none: *const ()) -> i32;
    }
    const CURRENCY: u32 = 15;
    const SIGN: u32 = 0x14;
    const THERE: u32 = 0x08;
    const ENGLISH: u32 = 0x1002;
    const WINDOWS: u32 = 1;

    unsafe extern "system" fn each(name: *const u16, _: u32, to: isize) -> i32 {
        // SAFETY: the call hands on the list it was given, which outlives it,
        // and names that end with a zero.
        unsafe {
            let names = &mut *(to as *mut Vec<Vec<u16>>);
            let count = (0..85).take_while(|i| *name.add(*i) != 0).count();
            names.push(std::slice::from_raw_parts(name, count).to_vec());
        }
        1
    }
    let ended = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let told = |ask: &dyn Fn(*mut u16, i32) -> i32| {
        let mut text = [0u16; 128];
        // The end of the text is counted as well.
        let count = usize::try_from(ask(text.as_mut_ptr(), 128)).ok()?;
        String::from_utf16(text.get(..count.checked_sub(1)?)?).ok()
    };
    let country = region()?;
    let place = ended(&country);
    // SAFETY: both buffers live through the call, which knows how long the
    // one it writes to is.
    let currency = told(&|to, count| unsafe { GetGeoInfoEx(place.as_ptr(), CURRENCY, to, count) })?;
    let mut names = Vec::<Vec<u16>>::new();
    // SAFETY: the list is lent for this call alone.
    unsafe { EnumSystemLocalesEx(each, WINDOWS, &raw mut names as isize, std::ptr::null()) };
    let end: Vec<u16> = format!("-{country}").encode_utf16().collect();
    let (mut name, mut there, mut signs) = (None, BTreeSet::new(), BTreeSet::new());
    for mut locale in names.into_iter().filter(|name| name.ends_with(&end)) {
        locale.push(0);
        // SAFETY: as above.
        let say =
            |kind| told(&|to, count| unsafe { GetLocaleInfoEx(locale.as_ptr(), kind, to, count) });
        name = name.or_else(|| say(ENGLISH));
        there.extend(say(THERE));
        signs.extend(say(SIGN));
    }
    Some(Home {
        country,
        currency,
        name: name.unwrap_or_default(),
        there: there.into_iter().collect(),
        signs: signs.into_iter().collect(),
    })
}

#[cfg(windows)]
fn system(usual: Person) -> Person {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, count: i32) -> i32;
    }
    const MEASURE: u32 = 0x0d;
    const MONTH_DAY: u32 = 0x78;
    const SHORT_TIME: u32 = 0x79;
    let told = |kind: u32| {
        let mut text = [0u16; 80];
        // SAFETY: the buffer lives through the call, which knows its length.
        // No name stands for what the person has chosen.
        let count = unsafe { GetLocaleInfoEx(std::ptr::null(), kind, text.as_mut_ptr(), 80) };
        // The end of the text is counted as well.
        let count = usize::try_from(count).ok()?.checked_sub(1)?;
        String::from_utf16(text.get(..count)?).ok()
    };
    let feet = told(MEASURE).map_or(usual.feet, |system| system == "1");
    Person {
        // There is no choice of its own for the temperature.
        fahrenheit: feet && usual.fahrenheit,
        feet,
        miles: feet || usual.miles && !usual.feet,
        twelve: told(SHORT_TIME).map_or(usual.twelve, |form| form.contains('h')),
        month_first: told(MONTH_DAY).map_or(usual.month_first, |form| form.starts_with('M')),
        country: region().map_or(usual.country, |name| two(&name)),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn home() -> Option<Home> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system(usual: Person) -> Person {
    usual
}
