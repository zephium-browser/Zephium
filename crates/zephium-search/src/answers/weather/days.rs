//! The days of a week, by the names pages have for them.

const NAMES: [(&str, &[&str]); 7] = [
    ("Monday", &["mon", "lun", "pon", "seg", "maa"]),
    ("Tuesday", &["tue", "mar", "die", "wto", "ter", "din"]),
    (
        "Wednesday",
        &["wed", "mer", "mit", "mié", "mie", "śro", "qua", "woe"],
    ),
    (
        "Thursday",
        &["thu", "jeu", "jue", "don", "gio", "czw", "qui"],
    ),
    ("Friday", &["fri", "ven", "vie", "fre", "pią", "sex", "vri"]),
    (
        "Saturday",
        &["sat", "sam", "sáb", "sab", "sob", "sonna", "zat"],
    ),
    ("Sunday", &["sun", "dim", "dom", "son", "nie", "zon"]),
];

/// What a day is called here, whatever the page calls it.
pub(super) fn called(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let is = |stems: &&[&str]| stems.iter().any(|stem| name.starts_with(stem));
    NAMES
        .iter()
        .find(|(_, stems)| is(stems))
        .map(|(day, _)| *day)
}

#[test]
fn a_day_has_one_name() {
    let weeks = [
        "Monday Tuesday Wednesday Thursday Friday Saturday Sunday",
        "lundi mardi mercredi jeudi vendredi samedi dimanche",
        "Montag Dienstag Mittwoch Donnerstag Freitag Sonnabend Sonntag",
        "lunes martes miércoles jueves viernes sábado domingo",
        "lunedì martedì mercoledì giovedì venerdì sabato domenica",
        "poniedziałek wtorek środa czwartek piątek sobota niedziela",
        "segunda-feira terça-feira quarta-feira quinta-feira sexta-feira sábado domingo",
        "maandag dinsdag woensdag donderdag vrijdag zaterdag zondag",
    ];
    let days: Vec<_> = NAMES.iter().map(|(day, _)| Some(*day)).collect();
    for week in weeks {
        let told: Vec<_> = week.split(' ').map(called).collect();
        assert_eq!(told, days, "{week}");
    }
    assert_eq!(called("today"), None);
}
