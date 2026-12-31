use super::about;

/// Searches that ask for a living fact, and which.
const FACTS: [(&str, &str); 40] = [
    ("dni wolne od pracy 2027", "Holidays"),
    ("ferie zimowe mazowieckie", "School"),
    ("niedziele handlowe", "Shops"),
    ("co znaczy serendypność", "Word"),
    ("ile kalorii ma banan", "Food"),
    ("3017620422003", "Food"),
    ("do kiedy wsparcie windows 10", "Support"),
    ("jakość powietrza w krakowie", "Air"),
    ("smog warszawa", "Air"),
    ("kiedy gra bayern", "Match"),
    ("mecz barcelony", "Match"),
    ("co zobaczyć w Krakowie", "ThingsToDo"),
    ("atrakcje Gdańsk", "ThingsToDo"),
    ("lodash 4.17.15 podatności", "Weak"),
    ("najnowsza wersja ripgrep", "Release"),
    ("bank holidays uk 2027", "Holidays"),
    ("public holidays germany", "Holidays"),
    ("what does ephemeral mean", "Word"),
    ("define serendipity", "Word"),
    ("calories in avocado", "Food"),
    ("ubuntu 22.04 end of life", "Support"),
    ("node 20 eol", "Support"),
    ("ripgrep latest release", "Release"),
    ("tokio-rs/tokio releases", "Release"),
    ("django 4.2.0 vulnerability", "Weak"),
    ("air quality berlin", "Air"),
    ("when do arsenal play", "Match"),
    ("liverpool next match", "Match"),
    ("things to do in porto", "ThingsToDo"),
    ("what to see in Rome", "ThingsToDo"),
    ("TypeError: cannot read property of undefined", "Trouble"),
    ("rust borrowed value does not live long enough", "Trouble"),
    ("how to merge two dictionaries in python", "Trouble"),
    ("feiertage bayern 2027", "Holidays"),
    ("schulferien berlin", "School"),
    ("was bedeutet Feierabend", "Word"),
    ("kalorien banane", "Food"),
    ("luftqualität münchen", "Air"),
    ("wann spielt dortmund", "Match"),
    ("sehenswürdigkeiten hamburg", "ThingsToDo"),
];

/// Searches that are for pages.
const PAGES: [&str; 40] = [
    "mouse",
    "java",
    "żabka",
    "rust",
    "bayern",
    "iphone 17",
    "python snake",
    "weather london",
    "kraków",
    "nutella",
    "ubuntu",
    "lodash",
    "arsenal",
    "smog",
    "ferie z dziećmi",
    "holidays in spain",
    "wakacje all inclusive",
    "święta wielkanocne przepisy",
    "how to tie a tie",
    "jak zrobić naleśniki",
    "ingredients for carbonara",
    "nutrition degree",
    "kalorie spalanie bieganie",
    "latest iphone",
    "latest version of windows",
    "gta 6 release date",
    "what does the fox say",
    "meaning of life",
    "exception to the rule",
    "how to remove rust from a car",
    "why is java coffee expensive",
    "end of life care",
    "kiedy gra sanah",
    "mecz polska niemcy",
    "atrakcje dla dzieci",
    "things to do when bored",
    "air jordan 1",
    "fixtures and fittings",
    "lodash vulnerability",
    "jan kowalski 600 100 200",
];

#[test]
fn a_living_fact_is_recognised_and_a_search_for_pages_is_left_alone() {
    let land = |words: &str| match words {
        w if w.contains("uk") || w.contains("arsenal") => ("GB", "en"),
        w if w.contains("feiertage") || w.contains("ferien") => ("DE", "de"),
        _ => ("PL", "pl"),
    };
    let mut wrong = Vec::new();
    for (words, sort) in FACTS {
        let (country, language) = land(words);
        let found = about(words, country, language);
        let named = found.as_ref().map(|about| format!("{about:?}"));
        if !named.as_deref().is_some_and(|n| n.starts_with(sort)) {
            wrong.push(format!("{words}: {named:?}, not {sort}"));
        }
    }
    for words in PAGES {
        let (country, language) = land(words);
        if let Some(found) = about(words, country, language) {
            wrong.push(format!("{words}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
