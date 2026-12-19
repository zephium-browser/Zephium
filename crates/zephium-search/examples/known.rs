//! Offline proof. Compare "baseline", "catalog" and "prefixes" for peak RSS.
use std::time::Instant;
use zephium_search::{answer_at, Action, Field, Rates};
fn main() {
    let profile = 1.into();
    let field = Field::new(profile, []);
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "answers" {
        let now = "2026-12-19T12:00:00+01:00[Europe/Warsaw]".parse().unwrap();
        let rates = Rates::parse(include_bytes!("../tests/fixtures/rates.json")).unwrap();
        let original = include_str!("../tests/fixtures/journeys.tsv")
            .lines()
            .skip(13)
            .take(14)
            .map(|s| s.split_once('\t').unwrap().0);
        println!("Query\tEnglish (US)\tPolish\tExpanded (Polish)");
        for q in original.chain([
            "time difference warsaw tokyo",
            "how many days until christmas",
            "18% tip on 64",
            "5 ft 11 in cm",
            "1 cup in ml",
            "3/4 of 260",
            "what is 12 eur + 23%",
        ]) {
            let answer = answer_at(q, Some(&rates), &now).unwrap_or_else(|| panic!("{q}"));
            println!(
                "{q}\t{}\t{}\t{}",
                answer.display("en-US", false),
                answer.display("pl-PL", false),
                answer.display("pl-PL", true)
            );
        }
        return;
    }
    // Give both RSS runs the same clock, regex and shortcut initialization.
    for q in [
        "time in Tokyo",
        "what is 18% of 260",
        "12 mi in km",
        "yt example",
        "unmatched words here",
    ] {
        std::hint::black_box(field.suggest(profile, q, None).unwrap());
    }
    let inputs: [&str; 80] = [
        "app",
        "git",
        "gh",
        "fig",
        "ardia",
        "stri",
        "ap",
        "apple",
        "ama",
        "goo",
        "yo",
        "you",
        "wi",
        "wiki",
        "arc",
        "not",
        "linear",
        "sl",
        "dis",
        "gitl",
        "rust",
        "py",
        "python",
        "lin",
        "ubu",
        "moz",
        "fir",
        "chrom",
        "vis",
        "doc",
        "kube",
        "kor",
        "swift",
        "react",
        "min",
        "ste",
        "rob",
        "xbo",
        "play",
        "net",
        "spo",
        "ins",
        "tel",
        "wh",
        "chat",
        "clau",
        "tes",
        "ike",
        "zal",
        "alleg",
        "le mo",
        "el pa",
        "der sp",
        "université",
        "universidad",
        "uniwersytet",
        "uni",
        "har",
        "mit",
        "bbc",
        "yout",
        "noti",
        "ar",
        "alle",
        "allegro",
        "one",
        "onet",
        "mba",
        "mbank",
        "inpo",
        "inpost",
        "pk",
        "pkp",
        "ott",
        "otto",
        "db",
        "deutsche b",
        "spa",
        "sparkasse",
        "spark",
    ];
    if mode == "baseline" {
        return;
    }
    let mut samples = Vec::new();
    if mode != "catalog" {
        println!("Locale\tPrefix\tFirst\tSecond\tThird\tMedian µs");
    }
    for locale in ["en-US", "pl-PL", "de-DE"] {
        let field = Field::new(profile, []).with_locale(locale);
        for q in inputs {
            if mode == "catalog" {
                for _ in 0..51 {
                    let start = Instant::now();
                    let rows = field.sites_starting_with(q);
                    samples.push(start.elapsed().as_nanos());
                    std::hint::black_box(rows);
                }
                continue;
            }
            let mut times = Vec::new();
            let measure = |times: &mut Vec<_>| {
                let start = Instant::now();
                let rows = field.suggest(profile, q, None).unwrap();
                times.push(start.elapsed().as_nanos());
                rows
            };
            let rows = measure(&mut times);
            for _ in 0..50 {
                std::hint::black_box(measure(&mut times));
            }
            times.sort_unstable();
            samples.extend_from_slice(&times);
            let row = |i: usize| {
                rows.get(i).map_or_else(
                    || "—".into(),
                    |r| {
                        if matches!(r.action, Action::Search(..)) {
                            return format!("Search {}", r.title);
                        }
                        r.kind
                            .map_or_else(|| r.title.clone(), |kind| format!("{} · {kind}", r.title))
                    },
                )
            };
            println!(
                "{locale}\t{q}\t{}\t{}\t{}\t{:.1}",
                row(0),
                row(1),
                row(2),
                times[25] as f64 / 1000.
            );
        }
    }
    if !samples.is_empty() {
        samples.sort_unstable();
        for p in [50, 95, 99, 100] {
            eprintln!(
                "p{p} {:.1} µs",
                samples[(samples.len() - 1) * p / 100] as f64 / 1000.
            );
        }
    }
}
