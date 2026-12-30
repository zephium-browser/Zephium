//! How this computer writes measures, clocks and dates, by what was chosen in
//! its own settings.

use zephium_search::{Home, Person};

/// Tells it to whatever is found from now on.
#[cfg(not(windows))]
pub fn read() {
    let usual = Person::of(&sys_locale::get_locale().unwrap_or_default());
    system(usual).set();
    if let Some(home) = home() {
        home.set();
    }
}

/// The two letters of a country.
#[cfg(any(windows, target_os = "macos", test))]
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

#[cfg(any(windows, test))]
#[derive(Default)]
struct Settings {
    geo: Option<String>,
    format: Option<String>,
    currency: Option<String>,
    measure: Option<String>,
    time: Option<String>,
    date: Option<String>,
}

#[cfg(any(windows, test))]
impl Settings {
    fn resolve(
        self,
        locale: &str,
        money: impl FnOnce(&str) -> Option<String>,
    ) -> (Person, Option<Home>) {
        let letters = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_uppercase());
        let format = self.format.filter(|s| letters(s, 2));
        // Windows also gives numeric region codes.
        let country = self
            .geo
            .filter(|s| letters(s, 2))
            .or_else(|| format.clone());
        let usual = match &format {
            Some(country) => {
                let language = locale.split(['-', '_', '.']).next().unwrap_or_default();
                Person::of(&format!("{language}-{country}"))
            }
            None => Person::of(locale),
        };
        let feet = match self.measure.as_deref() {
            Some("0") => false,
            Some("1") => true,
            _ => usual.feet,
        };
        let person = Person {
            fahrenheit: feet && usual.fahrenheit,
            feet,
            miles: feet || usual.miles && !usual.feet,
            twelve: self
                .time
                .and_then(|form| form.chars().find(|&c| matches!(c, 'h' | 'H')))
                .map_or(usual.twelve, |hour| hour == 'h'),
            month_first: self
                .date
                .and_then(|form| form.chars().find(|&c| matches!(c, 'M' | 'd')))
                .map_or(usual.month_first, |part| part == 'M'),
            country: country
                .as_deref()
                .and_then(two)
                .or(usual.country)
                .filter(|code| code.iter().all(u8::is_ascii_uppercase)),
        };
        let home = country.and_then(|country| {
            // Only a local format can change the currency.
            let currency = self
                .currency
                .filter(|s| format.as_ref() == Some(&country) && letters(s, 3))
                .or_else(|| money(&country).filter(|s| letters(s, 3)))?;
            Some(Home {
                country,
                currency,
                ..Home::default()
            })
        });
        (person, home)
    }
}

#[cfg(windows)]
pub fn read() {
    use ::windows::core::PCWSTR;
    use ::windows::Win32::Globalization::*;

    // A null locale includes the person's changes to the format.
    let told = |kind| {
        // SAFETY: the call writes at most the length of the slice.
        text(|to| unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(to)) })
    };
    let settings = Settings {
        // SAFETY: the buffer lives through the call.
        geo: text(|to| unsafe { GetUserDefaultGeoName(to) }),
        format: told(LOCALE_SISO3166CTRYNAME),
        currency: told(LOCALE_SINTLSYMBOL),
        measure: told(LOCALE_IMEASURE),
        time: told(LOCALE_SSHORTTIME),
        date: told(LOCALE_SMONTHDAY),
    };
    let locale = sys_locale::get_locale().unwrap_or_default();
    let (person, mut home) = settings.resolve(&locale, |country| {
        let place: Vec<_> = country.encode_utf16().chain([0]).collect();
        // SAFETY: the name ends in zero and both buffers outlive the call.
        text(|to| unsafe { GetGeoInfoEx(PCWSTR(place.as_ptr()), GEO_CURRENCYCODE, Some(to)) })
    });
    if let Some(home) = &mut home {
        names(home);
    }
    let (decimal, group) = zephium_system::figures();
    person.set_region(home);
    zephium_search::write_figures_as(decimal, group);
}

#[cfg(windows)]
fn text(ask: impl FnOnce(&mut [u16]) -> i32) -> Option<String> {
    let mut text = [0u16; 128];
    let count = usize::try_from(ask(&mut text)).ok()?;
    let (&0, value) = text.get(..count)?.split_last()? else {
        return None;
    };
    String::from_utf16(value).ok()
}

#[cfg(windows)]
fn names(home: &mut Home) {
    use ::windows::core::{BOOL, PCWSTR};
    use ::windows::Win32::{Foundation::LPARAM, Globalization::*};
    use std::collections::BTreeSet;

    struct Locales {
        end: Vec<u16>,
        names: Vec<Vec<u16>>,
    }

    unsafe extern "system" fn each(name: PCWSTR, _: u32, to: LPARAM) -> BOOL {
        // SAFETY: the list outlives the call. Locale names end in zero.
        unsafe {
            let locales = &mut *(to.0 as *mut Locales);
            let count = (0..85).take_while(|i| *name.0.add(*i) != 0).count();
            let name = std::slice::from_raw_parts(name.0, count);
            if name.ends_with(&locales.end) {
                locales.names.push(name.to_vec());
            }
        }
        true.into()
    }
    let mut locales = Locales {
        end: format!("-{}", home.country).encode_utf16().collect(),
        names: Vec::new(),
    };
    let to = LPARAM(&raw mut locales as isize);
    // SAFETY: the list is lent for this call alone.
    let _ = unsafe { EnumSystemLocalesEx(Some(each), LOCALE_WINDOWS, to, None) };
    let (mut name, mut there, mut signs) = (None, BTreeSet::new(), BTreeSet::new());
    for mut locale in locales.names {
        locale.push(0);
        // SAFETY: the name ends in zero and both buffers outlive the call.
        let say =
            |kind| text(|to| unsafe { GetLocaleInfoEx(PCWSTR(locale.as_ptr()), kind, Some(to)) });
        name = name.or_else(|| say(LOCALE_SENGCOUNTRY));
        there.extend(say(LOCALE_SNATIVECTRYNAME));
        signs.extend(say(LOCALE_SCURRENCY));
    }
    home.name = name.unwrap_or_default();
    home.there = there.into_iter().collect();
    home.signs = signs.into_iter().collect();
}

#[cfg(not(any(windows, target_os = "macos")))]
fn home() -> Option<Home> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system(usual: Person) -> Person {
    usual
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(geo: &str, format: &str, currency: &str) -> Settings {
        Settings {
            geo: Some(geo.into()),
            format: Some(format.into()),
            currency: Some(currency.into()),
            ..Settings::default()
        }
    }

    fn money(country: &str) -> Option<String> {
        match country {
            "PL" => Some("PLN".into()),
            "GB" => Some("GBP".into()),
            _ => None,
        }
    }

    #[test]
    fn only_a_matching_format_can_choose_the_currency() {
        for (format, currency, expected) in [
            ("GB", "GBP", "PLN"),
            ("US", "USD", "PLN"),
            ("PL", "EUR", "EUR"),
            ("PL", "eur", "PLN"),
            ("PL", "EU1", "PLN"),
            ("PL", "EU", "PLN"),
            ("PL", "EURX", "PLN"),
            ("PL", "€", "PLN"),
        ] {
            let (person, home) = settings("PL", format, currency).resolve("en-GB", money);
            assert_eq!(person.country, Some(*b"PL"));
            let home = home.unwrap();
            assert_eq!(home.country, "PL");
            assert_eq!(home.currency, expected);
        }
    }

    #[test]
    fn an_unusable_region_falls_back_to_the_format() {
        for geo in ["001", "419", "12", "P1", "é", ""] {
            let (person, home) = settings(geo, "PL", "").resolve("en-GB", money);
            assert_eq!(person.country, Some(*b"PL"));
            assert_eq!(home.unwrap().currency, "PLN");
        }
        let (person, home) = settings("001", "12", "GBP").resolve("en-GB", money);
        assert_eq!(person.country, Some(*b"GB"));
        assert!(home.is_none());
    }

    #[test]
    fn failed_reads_use_the_usual_values() {
        let (person, home) = Settings::default().resolve("en-GB", money);
        assert_eq!(person, Person::of("en-GB"));
        assert!(home.is_none());
        let missing = Settings {
            format: Some("PL".into()),
            ..Settings::default()
        };
        let (person, home) = missing.resolve("en-GB", money);
        assert_eq!(person.country, Some(*b"PL"));
        assert_eq!(home.unwrap().currency, "PLN");
        let (person, home) = settings("PL", "GB", "GBP").resolve("en-GB", |_| None);
        assert_eq!(person.country, Some(*b"PL"));
        assert!(home.is_none());
        let (_, home) = settings("PL", "PL", "").resolve("en-GB", |_| Some("123".into()));
        assert!(home.is_none());
    }

    #[test]
    fn a_new_format_changes_the_units_and_clock_with_the_same_language() {
        let us = Settings {
            measure: Some("1".into()),
            time: Some("h:mm tt".into()),
            date: Some("MMMM d".into()),
            ..settings("PL", "US", "USD")
        };
        let pl = Settings {
            measure: Some("0".into()),
            time: Some("HH:mm".into()),
            date: Some("d MMMM".into()),
            ..settings("PL", "PL", "EUR")
        };
        let (before, _) = us.resolve("pl-PL", money);
        let (after, _) = pl.resolve("pl-PL", money);
        assert_eq!(before.degrees(0, false), 32);
        assert_eq!(after.degrees(0, false), 0);
        assert_eq!(before.clock("15:00"), "3 PM");
        assert_eq!(after.clock("15:00"), "15:00");
        assert!(before.miles && before.feet && before.month_first);
        assert!(!after.miles && !after.feet && !after.month_first);
    }
}
