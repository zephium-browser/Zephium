//! Which language somebody writes in, told by the small words nobody can do
//! without. A name or a figure alone is in no language, and then nothing is
//! said: a guess would be worse.

/// A language, by the code and by the name one tells a writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spoken {
    pub code: &'static str,
    pub name: &'static str,
}

struct Known {
    is: Spoken,
    /// Its small words, the most telling ones.
    words: &'static str,
    /// Letters that hardly any other of these has.
    letters: &'static str,
}

const fn known(
    code: &'static str,
    name: &'static str,
    words: &'static str,
    letters: &'static str,
) -> Known {
    Known {
        is: Spoken { code, name },
        words,
        letters,
    }
}

const ALL: [Known; 13] = [
    known("en", "English", "the a an and or of to in is are was i my me you your we our it its with for on at from this that these what which how why when where who do does did can could should would will want need not no but if than then into about after before between cheaper better best under over without there have has make buy build learn", ""),
    known("pl", "Polish", "i w na z do się jest są nie jak co czy dla od po za przy mój moja moje mnie mam chcę który która które ale oraz albo gdzie kiedy dlaczego ile tylko już jeszcze bez przez jaki jaka jakie żeby będzie może ten ta to tego", "ąęłńśźż"),
    known("de", "German", "der die das und oder ist sind war ich mein meine wir uns du dein sie ein eine einen mit für auf aus von zu im am den dem des nicht kein wie was warum wann wo wer kann soll will brauche aber wenn als über nach vor zwischen ohne bis zum zur beim", "ß"),
    known("fr", "French", "le la les un une des et ou est sont je mon ma mes nous vous votre avec pour sur dans de du au aux ce cette que qui quoi comment pourquoi quand où ne pas plus mais si sans entre chez veux peux faire", "œêîû"),
    known("es", "Spanish", "el la los las un una y o es son yo mi mis nos con para por en de del al que qué cómo cuál cuándo dónde no pero si sin entre más quiero puedo necesito hacer está están este esta", "ñ¿¡"),
    known("it", "Italian", "il lo la gli le un uno una e o è sono io mio mia miei noi con per su in di del della dei al che cosa come perché quando dove non ma se senza tra più voglio posso fare questo questa", ""),
    known("pt", "Portuguese", "o a os as um uma e ou é são eu meu minha nós com para por em de do da dos das ao no na que qual como quando onde porque não mas se sem entre mais quero posso preciso fazer este esta", "ãõ"),
    known("nl", "Dutch", "de het een en of is zijn ik mijn wij ons je jouw met voor op uit van naar in niet geen hoe wat waarom wanneer waar wie kan moet wil maar als over zonder tussen meer beter dit dat deze", ""),
    known("cs", "Czech", "a v na s do se je jsou ne jak co zda pro od po za při můj moje mě mám chci který která které ale nebo kde kdy proč kolik jen už ještě bez přes jaký bude může ten ta to", "ěřů"),
    known("sv", "Swedish", "och eller är jag min mitt mina vi oss du din med för på av från till i inte ingen hur vad varför när var vem kan ska vill men om utan mellan mer bättre den det detta ett en", "å"),
    known("tr", "Turkish", "ve veya bir bu şu ne nasıl neden niçin kaç için ile mi mı değil var yok ben benim biz çok daha en gibi ama olarak sonra önce nerede hangi istiyorum", "ğış"),
    known("uk", "Ukrainian", "і й та або не в у на з до що як чи для від по за мій моя мені хочу який яка але де коли чому скільки тільки вже ще без це є", "іїєґ"),
    known("ru", "Russian", "и или не в на с до что как ли для от по за мой моя мне хочу который какая но где когда почему сколько только уже ещё без это есть", "ыэёъ"),
];

/// The language of `text`, where there is enough of it to tell.
pub fn language(text: &str) -> Option<Spoken> {
    if let Some(script) = script(text) {
        return Some(script);
    }
    let low = text.to_lowercase();
    let words: Vec<_> = low
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let mut points: Vec<(usize, Spoken)> = ALL
        .iter()
        .map(|known| {
            let small = |w: &&&str| known.words.split(' ').any(|k| k == **w);
            let small = words.iter().filter(small).count();
            let letters = low.chars().filter(|c| known.letters.contains(*c)).count();
            (2 * small + 2 * letters.min(4), known.is)
        })
        .collect();
    points.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let (first, second) = (points[0], points[1]);
    // One small word that several share, or one in a sea of names, says nothing.
    let clear = first.0 >= 2 && first.0 > second.0 && first.0 * 6 >= words.len();
    clear.then_some(first.1)
}

/// Those that are told by their letters alone.
fn script(text: &str) -> Option<Spoken> {
    let is = |code, name| Some(Spoken { code, name });
    let letters = text.chars().filter(|c| c.is_alphabetic()).count().max(1);
    let share = |of: &dyn Fn(char) -> bool| {
        text.chars().filter(|c| of(*c)).count() * 3 >= letters && text.chars().any(of)
    };
    if share(&|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        return is("ja", "Japanese");
    }
    if share(&|c| ('\u{ac00}'..='\u{d7af}').contains(&c)) {
        return is("ko", "Korean");
    }
    if share(&|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        return is("zh", "Chinese");
    }
    if share(&|c| ('\u{0370}'..='\u{03ff}').contains(&c)) {
        return is("el", "Greek");
    }
    if share(&|c| ('\u{0590}'..='\u{05ff}').contains(&c)) {
        return is("he", "Hebrew");
    }
    if share(&|c| ('\u{0600}'..='\u{06ff}').contains(&c)) {
        return is("ar", "Arabic");
    }
    None
}

/// The language a locale such as `pl-PL` stands for.
pub fn of_locale(locale: &str) -> Option<Spoken> {
    let code = locale.split(['-', '_']).next()?;
    let mut all = ALL.iter().map(|known| known.is);
    all.find(|is| is.code.eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_words_tell_the_language_and_names_do_not() {
        let of = |text: &str| language(text).map_or("", |l| l.code);
        for (text, code) in [
            ("i want to build a pc for gaming and local ai, around 9000 zł", "en"),
            ("compare lisbon and porto for a long weekend in march", "en"),
            ("how does attention in transformers actually work", "en"),
            ("and if it rains", "en"),
            ("headphones for a noisy office, i wear glasses and want to fold them, up to 1500 zł", "en"),
            ("tani telefon dla mamy, która tylko dzwoni", "pl"),
            ("Sony WH-1000XM6 to mój wybór: mocne ANC, składana konstrukcja i cena 1248,99 zł", "pl"),
            ("warum geht mein Brot nicht auf", "de"),
            ("pourquoi mon pain ne lève pas", "fr"),
            ("quiero aprender a tocar la guitarra", "es"),
            ("хочу навчитися грати на гітарі до літа", "uk"),
            ("почему мой хлеб не поднимается", "ru"),
            ("ギターを習いたい", "ja"),
            ("Intel i7", ""),
            ("espresso", ""),
            ("RTX 4090", ""),
            ("Sony WH-1000XM6 254 g", ""),
        ] {
            assert_eq!(of(text), code, "{text}");
        }
        assert_eq!(of_locale("pl-PL").unwrap().name, "Polish");
    }
}
