//! Whether a sentence is in the language somebody reads. A house speaks to a
//! country in its own language, and its results come in that one too, however
//! this computer is set.

/// The small words no sentence of a language does without.
const SMALL: [(&str, &str); 14] = [
    ("en", "the and of to is with for your from that are by we our you it in on this as a an at or i be can more not has was"),
    ("de", "der die das und ist mit für von den dem ein eine auf nicht sich im zu wir sie ihre"),
    ("fr", "le la les des et est une pour avec dans du sur vous nous votre qui que au par en a"),
    ("es", "el la los las de y es una para con del por que en tu su más nuestro al se a"),
    ("it", "il lo gli di e è una per con del della che nel sono tuo più i le da al a"),
    ("pt", "o os as de e é uma para com do da que em seu sua mais não no na dos a"),
    ("nl", "de het een en van is voor met op je zijn niet ook bij uit aan dat wij onze in"),
    ("pl", "i w z na do się jest oraz dla to nie że od przez ze po twój jak są o a"),
    ("cs", "a v na se je pro s z do že jsou od nebo které jako vaše náš po ve i"),
    ("sv", "och att det en i är för med på av som till den inte ett din vi från har om"),
    ("da", "og at det en i er for med på af som til den ikke et din vi fra har om"),
    ("tr", "ve bir bu için ile da de olarak en daha olan sizin çok her ya veya gibi"),
    ("ru", "и в на с для по не что это от из к как до вы мы о или его за"),
    ("uk", "і в на з для та не що це від до як ви ми про або його за у є"),
];
/// Letters that are written in no other of these.
const MARKS: [(&str, &str); 5] = [
    ("pl", "ąęłśżźćń"),
    ("de", "ß"),
    ("cs", "ěřů"),
    ("tr", "ğış"),
    ("uk", "їєґ"),
];

/// One of the small words no sentence does without, in any of them.
pub(crate) fn is_small(word: &str) -> bool {
    let mut all = SMALL.iter().flat_map(|(_, small)| small.split(' '));
    all.any(|small| small == word)
}

/// Not said while it could be either: a few names, or a language that isn't
/// known here.
pub(crate) fn is_foreign(text: &str, reads: &str) -> bool {
    let reads = reads.split(['-', '_']).next().unwrap_or_default();
    if !SMALL.iter().any(|(tongue, _)| *tongue == reads) {
        return false;
    }
    let text = text.to_lowercase();
    let words = || text.split(|c: char| !c.is_alphanumeric());
    let marked = |tongue: &str| {
        let marks = MARKS.iter().find(|(of, _)| *of == tongue);
        marks.is_some_and(|(_, marks)| text.contains(|c| marks.contains(c)))
    };
    let count = |(tongue, small): &(&str, &str)| {
        let said = words().filter(|word| small.split(' ').any(|s| s == *word));
        said.count() + 2 * usize::from(marked(tongue))
    };
    let own = SMALL.iter().find(|(tongue, _)| *tongue == reads);
    let own = own.map(count).unwrap_or_default();
    let other = SMALL.iter().filter(|(tongue, _)| *tongue != reads);
    let other = other.map(count).max().unwrap_or_default();
    // Another way of writing is another language, whatever it says.
    let is_cyrillic = |c: char| ('\u{400}'..'\u{530}').contains(&c);
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let strange = match reads {
        "ru" | "uk" => text.chars().filter(|c| c.is_ascii_alphabetic()).count(),
        _ => (text.chars())
            .filter(|c| is_cyrillic(*c) || ('\u{590}'..'\u{1e00}').contains(c) || *c >= '\u{3040}')
            .count(),
    };
    strange * 2 > letters || other >= 2 && other > own + own / 2
}

#[test]
fn a_sentence_in_another_language_is_known_by_its_small_words() {
    let polish = "Tesla przyspiesza przejście świata na zrównoważoną energię.";
    let german = "Die Kopfhörer sind mit bis zu 30 Stunden Akku für den Alltag gemacht.";
    let english = "Tesla is accelerating the world's transition to sustainable energy.";
    let names = "Model S, Model 3, Model X, Model Y";
    for (text, reads, foreign) in [
        (polish, "en", true),
        (polish, "pl-PL", false),
        (german, "en", true),
        (german, "de", false),
        (english, "en-GB", false),
        (english, "de", true),
        (names, "en", false),
        ("Тесла производит электромобили", "en", true),
        ("Tesla produces electric cars", "uk", true),
        ("世界を加速する", "en", true),
        // Not known here, so nothing is said of it.
        (english, "fi", false),
    ] {
        assert_eq!(is_foreign(text, reads), foreign, "{text} for {reads}");
    }
}
