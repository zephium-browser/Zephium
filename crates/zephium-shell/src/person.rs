//! How this computer writes measures, clocks and dates, by what was chosen in
//! its own settings.

use zephium_search::Person;

/// Tells it to whatever is found from now on.
pub fn read() {
    let usual = Person::of(&sys_locale::get_locale().unwrap_or_default());
    system(usual).set();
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

/// The country or region chosen in the settings, which is not a part of the
/// language there.
#[cfg(windows)]
fn home() -> Option<String> {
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
        country: home().map_or(usual.country, |name| two(&name)),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system(usual: Person) -> Person {
    usual
}
