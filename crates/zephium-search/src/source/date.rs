//! Search engines often place the date and the excerpt in adjacent spans.
use regex::Regex;
use std::sync::LazyLock;

static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    let month = concat!(
        r"(?:jan(?:uary|vier|uar)?|feb(?:ruary|ruar)?|mar(?:ch|s|zo)?|apr(?:il)?|may|jun[eo]?|jul[yo]?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?|",
        r"janv|févr(?:ier)?|avr(?:il)?|mai|juin|juil(?:let)?|août|déc(?:embre)?|märz|okt(?:ober)?|dez(?:ember)?|",
        r"ene(?:ro)?|febrero|abr(?:il)?|mayo|junio|julio|ago(?:sto)?|septiembre|octubre|noviembre|dic(?:iembre)?|",
        r"sty|lut|kwi|maj|cze|lip|sie|wrz|paź|lis|gru)\.?"
    );
    let day = r"(?:3[01]|[12][0-9]|0?[1-9])";
    let year = r"(?:19|20)[0-9]{2}";
    let number = r"[0-9]{1,3}";
    Regex::new(&format!(concat!(
        r"(?ix)^(?:{month}\s+{day},?\s+{year}|{day}\.?\s+(?:de\s+)?{month}\s+(?:de\s+)?{year}|",
        r"{year}-(?:0[1-9]|1[0-2])-{day}|",
        r"{number}\s+(?:(?:seconds?|minutes?|hours?|days?|weeks?|months?|years?)\s+ago|(?:min|godz|dzień|dni|tyg|mies)\.?\s+temu)|",
        r"il\s+y\s+a\s+{number}\s+(?:minutes?|heures?|jours?|semaines?|mois|ans?)|",
        r"vor\s+{number}\s+(?:Minuten?|Stunden?|Tagen?|Tag|Wochen?|Monaten?|Jahren?)|",
        r"hace\s+{number}\s+(?:minutos?|horas?|días?|semanas?|meses|mes|años?))"
    ), month=month,day=day,year=year,number=number)).expect("search date pattern")
});

pub(super) fn split(text: Option<String>) -> (Option<String>, Option<String>) {
    let Some(raw) = &text else {
        return (None, None);
    };
    let Some(date) = PREFIX.find(raw) else {
        return (None, text);
    };
    let tail = &raw[date.end()..];
    if tail.starts_with(|c: char| c.is_numeric() || c.is_lowercase()) {
        return (None, text);
    }
    let rest = tail.trim_start_matches(|c: char| c.is_whitespace() || "·—–-:|".contains(c));
    (
        Some(date.as_str().into()),
        (!rest.is_empty()).then(|| rest.into()),
    )
}

#[test]
fn separates_dates_without_eating_the_sentence() {
    for (date, sentence) in [
        ("May 12, 2026", "A city full of life"),
        ("Jan 10, 2026", "Looking for coffee"),
        ("1 day ago", "Here are the picks"),
        ("12 mai 2026", "Une ville"),
        ("3 dni temu", "Wybór"),
        ("vor 2 Tagen", "Die Stadt"),
        ("hace 1 día", "Una ciudad"),
        ("2026-12-19", "東京"),
    ] {
        assert_eq!(
            split(Some(format!("{date}{sentence}"))),
            (Some(date.into()), Some(sentence.into()))
        );
    }
    assert_eq!(
        split(Some("2 days ago — News".into())).1.as_deref(),
        Some("News")
    );
    for prose in [
        "May I help?",
        "1 day agouti",
        "May 12, 20260",
        "The year 2026",
    ] {
        assert_eq!(split(Some(prose.into())), (None, Some(prose.into())));
    }
}
