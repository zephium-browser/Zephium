//! How the sky looks, by the words a page has for it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
    Wind,
}

/// The beginnings of what pages call it. The first that is found counts:
/// "light rain with thunder" is a storm, and "partly sunny" is not clear.
const WORDS: [(Sky, &[&str]); 8] = [
    (
        Sky::Snow,
        &[
            "snow", "sleet", "blizzard", "neige", "schnee", "nieve", "neve", "nevic", "śnieg",
        ],
    ),
    (
        Sky::Storm,
        &[
            "thunder", "storm", "orage", "gewitter", "tormenta", "temporal", "burz", "trovoada",
        ],
    ),
    (
        Sky::Rain,
        &[
            "rain", "shower", "drizzle", "pluie", "averse", "bruine", "regen", "schauer", "niesel",
            "lluvia", "chubasc", "llovizna", "pioggia", "rovesci", "deszcz", "mżawka", "chuva",
        ],
    ),
    (
        Sky::Fog,
        &[
            "fog",
            "mist",
            "haz",
            "brouillard",
            "brume",
            "nebel",
            "dunst",
            "niebla",
            "neblina",
            "nebbia",
            "foschia",
            "mgł",
            "nevoeiro",
        ],
    ),
    (
        Sky::Partly,
        &[
            "partly",
            "partially",
            "mostly sunny",
            "mostly clear",
            "interval",
            "partiellement",
            "éclaircie",
            "plutôt ensoleillé",
            "teilweise",
            "heiter",
            "überwiegend sonnig",
            "parcialmente",
            "intervalos",
            "parzialmente",
            "poco nuvoloso",
            "częściow",
            "przeważnie słon",
            "parcial",
        ],
    ),
    (
        Sky::Cloudy,
        &[
            "cloud", "overcast", "nuag", "couvert", "wolk", "bewölkt", "bedeckt", "nublado",
            "nuboso", "nubes", "cubierto", "nuvol", "coperto", "chmur",
        ],
    ),
    (Sky::Wind, &["wind", "breez", "vent", "viento", "wietrz"]),
    (
        Sky::Clear,
        &[
            "clear",
            "sun",
            "fair",
            "ensoleillé",
            "soleil",
            "dégagé",
            "sonn",
            "klar",
            "sole",
            "despejado",
            "seren",
            "słon",
            "limpo",
        ],
    ),
];

impl Sky {
    pub fn name(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Partly => "Partly cloudy",
            Self::Cloudy => "Cloudy",
            Self::Fog => "Fog",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Storm => "Thunderstorms",
            Self::Wind => "Windy",
        }
    }

    pub fn read(words: &str) -> Option<Self> {
        // "Without clouds" is clear.
        let words = words.to_lowercase().replace("bezchmurn", "klar");
        let of = |stems: &&[&str]| stems.iter().any(|stem| words.contains(stem));
        let mut all = WORDS.iter();
        all.find(|(_, stems)| of(stems)).map(|(sky, _)| *sky)
    }
}

#[test]
fn a_sky_is_known_in_the_words_of_a_page() {
    for (words, want) in [
        ("Clear", Some(Sky::Clear)),
        ("Sunny", Some(Sky::Clear)),
        ("Partly sunny", Some(Sky::Partly)),
        ("Mostly cloudy", Some(Sky::Cloudy)),
        ("Light rain", Some(Sky::Rain)),
        ("Snow showers", Some(Sky::Snow)),
        ("Scattered thunderstorms", Some(Sky::Storm)),
        ("Forte pluie", Some(Sky::Rain)),
        ("Partiellement ensoleillé", Some(Sky::Partly)),
        ("Nuageux dans l'ensemble", Some(Sky::Cloudy)),
        ("Überwiegend bewölkt", Some(Sky::Cloudy)),
        ("Bezchmurnie", Some(Sky::Clear)),
        ("Zachmurzenie duże", Some(Sky::Cloudy)),
        ("Nuit étoilée", None),
        ("", None),
    ] {
        assert_eq!(Sky::read(words), want, "{words}");
    }
}
