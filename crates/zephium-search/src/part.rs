//! The parts of a thing's own site, named the way a person would say them.
//! A results page gives each the title of its page, "Official Harbour Museum
//! Ticket Office", where "Tickets" is all there is to read.

use crate::words::{capital, joined, tokens};

/// A kind of part that sites have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Download,
    Tickets,
    Releases,
    SignIn,
    SignUp,
    UsedCars,
    NewCars,
    Reservations,
    Pricing,
    Extensions,
    Templates,
    Docs,
    Developers,
    Hours,
    Locations,
    Standings,
    Squad,
    Tour,
    Calendar,
    Shop,
    Menu,
    Support,
    Help,
    Community,
    Education,
    Business,
    Investors,
    Careers,
    Contact,
    News,
    Blog,
    Videos,
    Gallery,
    Account,
    Features,
    About,
    Legal,
}

/// The words of one kind, with a comma between them.
struct Words {
    part: Part,
    /// Tells the kind wherever it stands.
    within: &'static str,
    /// Tells it only as the whole title: it means other things in a sentence.
    alone: &'static str,
}

const fn words(part: Part, within: &'static str, alone: &'static str) -> Words {
    Words {
        part,
        within,
        alone,
    }
}

/// In order: where a title speaks of two kinds, the one above is meant.
const TABLE: &[Words] = &[
    words(
        Part::Download,
        "download,downloads,install,get the app,pobierz,pobieranie,do pobrania,herunterladen,\
         télécharger,téléchargement,téléchargements,descargar,descargas,baixar,scarica,scaricare,\
         downloaden,завантажити,завантаження,stáhnout,ke stažení",
        "descarga",
    ),
    words(
        Part::Tickets,
        "tickets,ticket,bilety,bilet,eintrittskarten,billets,billetterie,boletos,ingressos,\
         bilhetes,biglietti,biglietteria,kaartjes,квитки,vstupenky",
        "entradas",
    ),
    words(
        Part::Releases,
        "release notes,releases,changelog,what s new,whats new,co nowego,lista zmian,\
         versionshinweise,notes de version,notas de versión,note di rilascio,що нового,\
         co je nového",
        "",
    ),
    words(
        Part::SignIn,
        "sign in,log in,login,signin,zaloguj,logowanie,anmelden,einloggen,connexion,\
         se connecter,iniciar sesión,accedi,inloggen,увійти,přihlásit,přihlášení",
        "entrar,acceder,вхід",
    ),
    words(
        Part::SignUp,
        "sign up,signup,register,create account,create an account,zarejestruj,rejestracja,\
         registrieren,s inscrire,registrarse,regístrate,cadastre se,iscriviti,registreren,\
         реєстрація,registrace",
        "inscription,registro",
    ),
    words(
        Part::UsedCars,
        "used cars,used vehicles,pre owned,pojazdy używane,samochody używane,używane samochody,\
         gebrauchtwagen,voitures d occasion,coches de segunda mano,carros usados,auto usate,\
         вживані авто,ojeté vozy",
        "",
    ),
    words(
        Part::NewCars,
        "new cars,new vehicles,nowe samochody,nowe dostępne samochody,neuwagen,voitures neuves,\
         coches nuevos,carros novos,auto nuove,nieuwe auto s,нові авто,nové vozy",
        "",
    ),
    words(
        Part::Reservations,
        "reservations,reservation,book a table,book now,rezerwacja,rezerwacje,reservierung,\
         réservation,réservations,reservas,prenotazioni,prenota,reserveren,бронювання,rezervace",
        "booking,bookings",
    ),
    words(
        Part::Pricing,
        "pricing,prices,price list,cennik,ceny,preise,tarifs,prix,precios,preços,prezzi,prijzen,\
         тарифи,ціни,ceník",
        "plans",
    ),
    words(
        Part::Extensions,
        "extensions,plugins,add ons,addons,web store,wtyczki,rozszerzenia,erweiterungen,\
         розширення,rozšíření",
        "",
    ),
    words(
        Part::Templates,
        "templates,szablony,vorlagen,plantillas,sjablonen,шаблони,šablony",
        "",
    ),
    words(
        Part::Docs,
        "docs,documentation,dokumentacja,dokumentation,documentación,documentação,\
         documentazione,documentatie,документація,dokumentace",
        "",
    ),
    words(
        Part::Developers,
        "developers,for developers,dla programistów,entwickler,développeurs,desarrolladores,\
         desenvolvedores,sviluppatori,ontwikkelaars,розробникам,vývojáři",
        "developer",
    ),
    words(
        Part::Hours,
        "opening hours,opening times,godziny otwarcia,öffnungszeiten,horaires,openingstijden,\
         години роботи,графік роботи,otevírací doba",
        "hours,horario,horarios,orari",
    ),
    words(
        Part::Locations,
        "locations,store locator,find a store,lokalizacje,standorte,ubicaciones,localizações,\
         locaties,pobočky,адреси",
        "",
    ),
    words(
        Part::Standings,
        "standings,classement,clasificación,classificação,classifica,турнірна таблиця",
        "table,tabela,tabelle,tabulka",
    ),
    words(
        Part::Squad,
        "squad,roster,players,kadra,zawodnicy,mannschaftskader,effectif,plantilla,plantel,\
         selectie,гравці,soupiska",
        "kader",
    ),
    words(
        Part::Tour,
        "tour dates,on tour,concerts,concert dates,koncerty,trasa koncertowa,konzerte,tournée,\
         conciertos,concertos,concerti,concerten,концерти",
        "tour,gira",
    ),
    words(
        Part::Calendar,
        "calendar,schedule,fixtures,kalendarz,terminarz,kalender,spielplan,calendrier,\
         calendario,calendário,календар,kalendář,rozpis",
        "agenda",
    ),
    words(
        Part::Shop,
        "shop,store,sklep,boutique,tienda,loja,negozio,winkel,webshop,магазин,крамниця,obchod,\
         eshop",
        "",
    ),
    words(
        Part::Menu,
        "menu,speisekarte,cardápio,menukaart,меню,jídelní lístek",
        "carta",
    ),
    words(
        Part::Support,
        "support,wsparcie,kundendienst,obsługa klienta,assistance,soporte,suporte,supporto,\
         assistenza,ondersteuning,klantenservice,підтримка,podpora",
        "",
    ),
    words(
        Part::Help,
        "help,faq,faqs,pomoc,hilfe,aide,ayuda,ajuda,aiuto,допомога,довідка,nápověda",
        "",
    ),
    words(
        Part::Community,
        "community,forum,forums,społeczność,communauté,comunidad,comunidade,comunità,спільнота,\
         komunita",
        "",
    ),
    words(
        Part::Education,
        "education,for students,edukacja,dla edukacji,bildung,éducation,educación,educação,\
         istruzione,onderwijs,освіта,vzdělávání",
        "",
    ),
    words(
        Part::Business,
        "business,enterprise,dla firm,für unternehmen,entreprises,para empresas,per le aziende,\
         zakelijk,для бізнесу,pro firmy",
        "empresas,aziende",
    ),
    words(
        Part::Investors,
        "investors,investor relations,relacje inwestorskie,inwestorzy,investoren,investisseurs,\
         inversores,inversionistas,investidores,investitori,інвесторам,investoři",
        "",
    ),
    words(
        Part::Careers,
        "careers,jobs,kariera,oferty pracy,karriere,stellenangebote,carrières,recrutement,\
         empleo,carreiras,lavora con noi,vacatures,вакансії,кар єра,kariéra",
        "praca",
    ),
    words(
        Part::Contact,
        "contact,contact us,kontakt,contacto,contato,contatti,контакти",
        "",
    ),
    words(
        Part::News,
        "news,newsroom,aktualności,wiadomości,nachrichten,neuigkeiten,aktuelles,actualités,\
         noticias,notícias,notizie,nieuws,новини,novinky,aktuality",
        "",
    ),
    words(Part::Blog, "blog,блог", ""),
    words(
        Part::Videos,
        "videos,vídeos,vidéos",
        "wideo,filmy,video,відео",
    ),
    words(
        Part::Gallery,
        "gallery,photos,galeria,galerie,galería,galleria,fotos,zdjęcia,галерея,фото,fotogalerie",
        "",
    ),
    words(
        Part::Account,
        "my account,moje konto,mon compte,mi cuenta,minha conta,mein konto,мій кабінет,můj účet",
        "account,konto,compte,cuenta,conta,účet",
    ),
    words(
        Part::Features,
        "features,funkcje,funktionen,fonctionnalités,funciones,funcionalidades,funzionalità,\
         functies,функції,funkce",
        "",
    ),
    words(
        Part::About,
        "about us,o nas,o firmie,über uns,à propos,qui sommes nous,sobre nosotros,quiénes somos,\
         sobre nós,chi siamo,over ons,про нас",
        "about",
    ),
    words(
        Part::Legal,
        "privacy policy,terms of service,terms of use,polityka prywatności,prywatność,regulamin,\
         datenschutz,impressum,confidentialité,privacidad,privacidade,конфіденційності",
        "privacy,terms,legal",
    ),
];

/// A title with more words than this is a sentence, and a word far into it
/// says little of what the page is.
const SENTENCE: usize = 6;

impl Part {
    /// The kind a title speaks of, apart from the name of the `thing`.
    pub fn of(title: &str, thing: &str) -> Option<Self> {
        let mut words = plain(title);
        take_out(&mut words, &name_of(thing));
        // Stores of programs are known by these names and sell no part here.
        for store in ["app store", "play store"] {
            take_out(&mut words, &plain(store));
        }
        if words.is_empty() {
            return None;
        }
        let long = words.len() > SENTENCE;
        TABLE.iter().find_map(|kind| {
            let is_specific = matches!(kind.part, Self::Download | Self::Tickets);
            let within = kind.within.split(',').any(|phrase| {
                let at = find(&words, &plain(phrase));
                at.is_some_and(|at| !long || at < 3 || is_specific)
            });
            let alone = || kind.alone.split(',').any(|phrase| words == plain(phrase));
            (within || alone()).then_some(kind.part)
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Download => "Download",
            Self::Tickets => "Tickets",
            Self::Releases => "Release notes",
            Self::SignIn => "Sign in",
            Self::SignUp => "Sign up",
            Self::UsedCars => "Used cars",
            Self::NewCars => "New cars",
            Self::Reservations => "Reservations",
            Self::Pricing => "Pricing",
            Self::Extensions => "Extensions",
            Self::Templates => "Templates",
            Self::Docs => "Docs",
            Self::Developers => "Developers",
            Self::Hours => "Hours",
            Self::Locations => "Locations",
            Self::Standings => "Standings",
            Self::Squad => "Squad",
            Self::Tour => "Tour dates",
            Self::Calendar => "Calendar",
            Self::Shop => "Shop",
            Self::Menu => "Menu",
            Self::Support => "Support",
            Self::Help => "Help",
            Self::Community => "Community",
            Self::Education => "Education",
            Self::Business => "Business",
            Self::Investors => "Investors",
            Self::Careers => "Careers",
            Self::Contact => "Contact",
            Self::News => "News",
            Self::Blog => "Blog",
            Self::Videos => "Videos",
            Self::Gallery => "Gallery",
            Self::Account => "Account",
            Self::Features => "Features",
            Self::About => "About",
            Self::Legal => "Legal",
        }
    }
}

/// A part's title as short as it can be said.
pub fn short(title: &str, thing: &str) -> String {
    // Which computer it is for is worth more than one short word.
    let is_for = |part: Part| part == Part::Download && plain(title).iter().any(|w| is_system(w));
    if let Some(part) = Part::of(title, thing).filter(|part| !is_for(*part)) {
        return part.name().to_owned();
    }
    let whole = title.trim();
    let name = name_of(thing);
    let rest = without_name(without_site(whole, &name), &name);
    let rest = if rest.is_empty() { whole } else { rest };
    // "iPhone" and "macOS" are written as they are.
    let mut first = rest.chars().take_while(|c| c.is_alphanumeric()).skip(1);
    match first.any(char::is_uppercase) {
        true => rest.to_owned(),
        false => capital(rest),
    }
}

fn is_system(word: &str) -> bool {
    const ALL: [&str; 7] = ["android", "ios", "ipad", "iphone", "linux", "mac", "macos"];
    word == "windows" || ALL.contains(&word)
}

/// Words as they are compared: lower case and without accents, so that what
/// is typed without them is found as well.
fn plain(text: &str) -> Vec<String> {
    let bare = |c| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ą' => 'a',
        'ç' | 'č' | 'ć' => 'c',
        'ď' => 'd',
        'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ę' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ř' => 'r',
        'ś' | 'š' => 's',
        'ť' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    };
    let words = tokens(text);
    let bared = words.iter().map(|w| w.chars().map(bare).collect());
    bared.collect()
}

/// The words of the thing's name, without what is said of it in brackets.
fn name_of(thing: &str) -> Vec<String> {
    let mut name = plain(thing.split('(').next().unwrap_or_default());
    if name.len() > 1 && name[0] == "the" {
        name.remove(0);
    }
    name
}

/// Where `phrase` stands among `words`, as whole words.
fn find(words: &[String], phrase: &[String]) -> Option<usize> {
    if phrase.is_empty() {
        return None;
    }
    words.windows(phrase.len()).position(|w| w == phrase)
}

fn take_out(words: &mut Vec<String>, phrase: &[String]) {
    while let Some(at) = find(words, phrase) {
        words.drain(at..at + phrase.len());
    }
}

/// Whether a piece of a title says no more than whose site it is.
fn is_site(piece: &str, name: &[String]) -> bool {
    let mut words = plain(piece);
    if name.is_empty() || words.is_empty() {
        return false;
    }
    let whole = name.concat();
    if piece.contains('.') && !piece.contains(' ') {
        return joined(&words.concat()).contains(&whole);
    }
    if words.concat() == whole {
        return true;
    }
    let all = words.len();
    take_out(&mut words, name);
    let filler = ["the", "official", "site", "website", "homepage", "com"];
    words.len() < all && words.iter().all(|w| filler.contains(&w.as_str()))
}

/// The title without the pieces before and after that are only its site.
fn without_site<'a>(mut title: &'a str, name: &[String]) -> &'a str {
    const BETWEEN: [&str; 7] = [" - ", " | ", " – ", " — ", " · ", " • ", ": "];
    loop {
        // The end first: of "Harbour - harbour.example" the name is kept.
        let last = BETWEEN.iter().filter_map(|b| title.rsplit_once(b));
        if let Some((rest, _)) = last
            .filter(|(_, piece)| is_site(piece, name))
            .max_by_key(|(rest, _)| rest.len())
        {
            title = rest.trim();
            continue;
        }
        let first = BETWEEN.iter().filter_map(|b| title.split_once(b));
        match first
            .filter(|(piece, _)| is_site(piece, name))
            .max_by_key(|(_, rest)| rest.len())
        {
            Some((_, rest)) => title = rest.trim(),
            None => return title,
        }
    }
}

/// Where each word begins and ends.
fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
        let end = at + c.len_utf8();
        match spans.last_mut() {
            Some(last) if last.1 == at => last.1 = end,
            _ => spans.push((at, end)),
        }
    }
    spans
}

/// The title without the thing's name at its start or end, where what is left
/// can stand by itself.
fn without_name<'a>(title: &'a str, name: &[String]) -> &'a str {
    // They hang on the name: "for Windows", "History of the".
    const JOINING: [&str; 11] = [
        "and", "at", "by", "for", "from", "in", "of", "on", "the", "to", "with",
    ];
    let spans = spans(title);
    let count = name.len();
    if count == 0 || spans.len() <= count {
        return title;
    }
    let says_name = |spans: &[(usize, usize)]| {
        let said = plain(&title[spans[0].0..spans[spans.len() - 1].1]);
        said == name
    };
    let between = |c: char| c.is_whitespace() || "-|–—:·•,".contains(c);
    let hangs = |word: &str| JOINING.contains(&word);
    if says_name(&spans[..count]) {
        let rest = &title[spans[count - 1].1..];
        // Not out of "Harbour's" or "harbour.example".
        let is_apart = rest.starts_with(between);
        let rest = rest.trim_start_matches(between);
        let words = plain(rest);
        // After a maker's name one word is a product's name: "Apple TV".
        let product = words.len() == 1;
        if is_apart && !product && words.first().is_some_and(|w| !hangs(w)) {
            return rest;
        }
    } else if says_name(&spans[spans.len() - count..]) {
        let rest = title[..spans[spans.len() - count].0].trim_end_matches(between);
        if plain(rest).last().is_some_and(|w| !hangs(w)) {
            return rest;
        }
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_parts_get_our_name() {
        for (title, thing, part) in [
            ("O Obsidian - Pomoc Obsidian", "Obsidian", Part::Help),
            (
                "Official Eiffel Tower Ticket Office",
                "Eiffel Tower",
                Part::Tickets,
            ),
            ("Prices & Times", "Eiffel Tower", Part::Pricing),
            ("Obsidian Login", "Obsidian", Part::SignIn),
            ("Login", "Figma", Part::SignIn),
            ("Downloads", "Figma", Part::Download),
            ("Download", "Obsidian", Part::Download),
            ("Pricing", "Obsidian", Part::Pricing),
            ("Education", "Figma", Part::Education),
            ("Features", "Blender", Part::Features),
            ("Support", "Apple", Part::Support),
            ("Internetowy sklep Apple Store", "Apple", Part::Shop),
            ("Nowe Dostępne Samochody", "Tesla", Part::NewCars),
            ("Certyfikowane pojazdy używane", "Tesla", Part::UsedCars),
            ("certyfikowane pojazdy uzywane", "Tesla", Part::UsedCars),
            ("Release Notes", "Obsidian", Part::Releases),
            ("Help & Support", "Figma", Part::Support),
            ("Öffnungszeiten", "Museum", Part::Hours),
            ("Télécharger Blender", "Blender", Part::Download),
            ("Kontakt", "Sklep", Part::Contact),
            ("Квитки", "Театр", Part::Tickets),
            (
                "Plan your visit and buy tickets online today",
                "Louvre",
                Part::Tickets,
            ),
        ] {
            assert_eq!(Part::of(title, thing), Some(part), "{title}");
        }
    }

    #[test]
    fn names_of_things_and_products_are_no_kind() {
        for (title, thing) in [
            ("Apple TV", "Apple"),
            ("Apple Music", "Apple"),
            ("Apple Watch", "Apple"),
            ("Mac", "Apple"),
            ("iPhone", "Apple"),
            ("App Store", "Apple"),
            ("Model Y", "Tesla"),
            ("Prime Video", "Amazon"),
            ("Discord", "Discord"),
            ("Store", "Store"),
            ("The Download Festival", "Download Festival"),
            ("Workshop", "Figma"),
            ("The Tower", "Eiffel Tower"),
            ("Virtual tour of the monument", "Eiffel Tower"),
            ("How the old ferry came to have a shop", "Harbour"),
            ("", "Harbour"),
        ] {
            assert_eq!(Part::of(title, thing), None, "{title}");
        }
    }

    #[test]
    fn other_titles_are_made_short() {
        for (title, thing, want) in [
            ("Model Y", "Tesla", "Model Y"),
            ("iPhone", "Apple", "iPhone"),
            ("Apple TV", "Apple", "Apple TV"),
            ("Figma Make", "Figma", "Figma Make"),
            ("Obsidian for Windows", "Obsidian", "Obsidian for Windows"),
            ("Obsidian's story", "Obsidian", "Obsidian's story"),
            ("History", "Eiffel Tower", "History"),
            (
                "history of the Eiffel Tower",
                "Eiffel Tower",
                "History of the Eiffel Tower",
            ),
            ("The Tower", "Eiffel Tower", "The Tower"),
            ("Create a vault", "Obsidian", "Create a vault"),
            (
                "Animation & Rigging - blender.org",
                "Blender",
                "Animation & Rigging",
            ),
            ("Blender | Requirements", "Blender", "Requirements"),
            ("Canvas: Obsidian", "Obsidian", "Canvas"),
            ("Dune: Part Two", "Dune", "Part Two"),
            (" Obsidian ", "Obsidian", "Obsidian"),
            ("Obsidian - obsidian.md", "Obsidian", "Obsidian"),
            ("", "Obsidian", ""),
        ] {
            assert_eq!(short(title, thing), want, "{title}");
        }
    }
}
