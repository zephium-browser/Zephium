//! Matching forms for the task line.
pub(super) fn duration(word: &str) -> Option<u32> {
    let at = word.find(|c: char| !c.is_ascii_digit())?;
    let (n, unit) = word.split_at(at);
    let minutes = n.parse::<u32>().ok()?.checked_mul(match unit {
        "min" | "mins" | "minutes" | "minuten" | "minut" => 1,
        "h" | "hour" | "hr" | "hrs" | "hours" | "std" | "godz" => 60,
        _ => return None,
    })?;
    (1..=zephium_core::tasks::MAX_TASK_DURATION)
        .contains(&minutes)
        .then_some(minutes)
}

// Normalize only the matching copy. Titles and marked offsets retain the original UTF-8.
pub(super) fn canonical(word: &str) -> &str {
    match word {
        "heute" | "dziś" | "dzisiaj" => "today",
        "morgen" | "jutro" => "tomorrow",
        "übermorgen" | "pojutrze" => "aftertomorrow",
        "irgendwann" | "kiedyś" => "someday",
        "w" | "we" => "on",
        "um" | "o" => "at",
        "bis" | "do" => "by",
        "za" => "in",
        "nächste" | "nächsten" | "nächstes" | "przyszły" | "przyszłą" | "następny" | "następną" => {
            "next"
        }
        "jeden" | "jede" | "jedes" | "alle" | "co" => "every",
        "täglich" | "codziennie" => "daily",
        "werktag" | "werktags" => "weekday",
        "und" | "i" => "and",
        "tag" | "tage" | "tagen" | "dzień" | "dni" => "day",
        "woche" | "wochen" | "tydzień" | "tygodnie" | "tygodni" => "week",
        "monat" | "monate" | "monaten" | "miesiąc" | "miesiące" | "miesięcy" => "month",
        "jahr" | "jahre" | "jahren" | "rok" | "lata" | "lat" => "year",
        "montag" | "montags" | "poniedziałek" => "monday",
        "dienstag" | "dienstags" | "wtorek" => "tuesday",
        "mittwoch" | "mittwochs" | "środę" | "środa" => "wednesday",
        "donnerstag" | "donnerstags" | "czwartek" => "thursday",
        "freitag" | "freitags" | "piątek" => "friday",
        "samstag" | "samstags" | "sobotę" | "sobota" => "saturday",
        "sonntag" | "sonntags" | "niedzielę" | "niedziela" => "sunday",
        "januar" | "stycznia" | "sty" => "january",
        "februar" | "lutego" | "lut" => "february",
        "märz" | "marca" => "march",
        "kwietnia" | "kwi" => "april",
        "mai" | "maja" | "maj" => "may",
        "juni" | "czerwca" | "cze" => "june",
        "juli" | "lipca" | "lip" => "july",
        "sierpnia" | "sie" => "august",
        "września" | "wrz" => "september",
        "oktober" | "okt" | "października" | "paź" => "october",
        "listopada" | "lis" => "november",
        "dezember" | "dez" | "grudnia" | "gru" => "december",
        _ => word,
    }
}
