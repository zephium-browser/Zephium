//! The person: Marta, who cuts films for a living in Kraków, keeps a small
//! open tool for it, is looking for a flat, and goes to Japan in April. All of
//! it is made up. A line is `address|title`.

pub struct Subject {
    /// Its workspace, or none for what only ever lands on Today.
    pub workspace: &'static str,
    /// The days ago its workspace begins and is last worked in.
    pub span: (u32, u32),
    pub searches: &'static [&'static str],
    pub pages: &'static str,
}

pub const SUBJECTS: &[Subject] = &[
    Subject {
        workspace: "Pottery studio film",
        span: (27, 0),
        searches: &[
            "short documentary structure 8 minutes",
            "how to film a pottery wheel close up",
            "macro lens for hands at work",
            "clay sound design field recording",
            "kiln opening slow motion frame rate",
            "davinci resolve warm earthy grade",
            "interview lighting window side",
            "royalty free cello ambient",
            "handheld vs tripod documentary craft",
            "davinci resolve noise reduction settings",
            "wireless lavalier under apron",
            "title typography for documentary",
            "l-cut j-cut interview pacing",
            "film festival short documentary deadline 2027",
            "export settings youtube 4k hdr",
            "colour of fired stoneware glaze",
        ],
        pages: "vimeo.com/categories/documentary|Short documentaries about craft and the people who make things
en.wikipedia.org/wiki/Pottery|Pottery
en.wikipedia.org/wiki/Potter%27s_wheel|Potter's wheel
youtube.com/watch?v=wheel-closeups|Filming hands at the wheel: three lens choices compared
youtube.com/watch?v=kiln-slowmo|Kiln opening in slow motion
blackmagicdesign.com/products/davinciresolve|DaVinci Resolve – Professional Editing, Color, Effects and Audio
blackmagicdesign.com/support|DaVinci Resolve support and downloads
dpreview.com/reviews/macro-90mm|90mm macro lenses for craft and product work
dpreview.com/articles/window-light|One window and a bounce card: interview light for small rooms
thomann.de/de/mikrofone|Mikrofone – Online-Shop mit großer Auswahl und persönlicher Beratung
thomann.de/de/lavalier|Lavaliermikrofone für Interviews: worauf es ankommt
rode.com/microphones/wireless-go|Wireless GO II – compact wireless microphone system
freesound.org/search/?q=clay|Sounds of wet clay, tools and water
freesound.org/search/?q=kiln|Kiln room ambience, long takes
musopen.org/music|Cello pieces in the public domain
artlist.io/royalty-free-music/ambient|Ambient music for films
fonts.google.com/specimen/Fraunces|Fraunces – a soft serif for titles
fonts.google.com/specimen/Instrument+Serif|Instrument Serif
support.google.com/youtube/answer/1722171|Recommended upload encoding settings
ffmpeg.org/ffmpeg-filters.html|FFmpeg Filters Documentation
filmfestivals.example.org/shorts-2027|Short Documentary Festival 2027 – submissions close 31 January
krakowfilm.example.org/open-call|Kraków short film open call: documentary, animation and everything that fits in neither, with screenings in the old tram depot through the spring
noborizaka.example.jp/kama|登り窯の焚き方 - 薪窯で器を焼く三日間の記録
pracownia.example.org|Pracownia ceramiczna na Kazimierzu – warsztaty i wypał
pracownia.example.org/warsztaty|Warsztaty na kole dla początkujących
nofilmschool.com/interview-pacing|Cutting interviews: when to let a silence stay
nofilmschool.com/j-cuts|J-cuts and L-cuts, shown with real scenes
kodak.example.org/print-emulation|What print emulation does to skin and clay
youtube.com/watch?v=grade-earth|Grading warm earth tones without orange skin
youtube.com/watch?v=sound-hands|Recording the sound of hands
reddit.com/r/videography|Videography: show us your craft films
reddit.com/r/editors|Editors: how long is your first cut?
bhphotovideo.com/c/product/nd-filter|Variable ND filters, tested
store.example.org/sd-cards|V90 SD cards compared
manual.example.org/fx3-slowmo|S&Q mode: frame rates and record settings
lutify.example.org/film-looks|Film looks for documentary work
audiotheme.example.org/room-tone|Room tone, and why to record a full minute of it
docs.google.com/document/film-script|Studio film – questions for Halina
drive.google.com/folder/rushes|Rushes, day one and two
calendar.google.com/studio|Studio visit, Thursday",
    },
    Subject {
        workspace: "Flat in Kraków",
        span: (22, 1),
        searches: &[
            "mieszkanie 2 pokoje Podgórze wynajem",
            "mieszkanie na wynajem Kazimierz balkon",
            "czynsz administracyjny co obejmuje",
            "umowa najmu okazjonalnego wzór",
            "kaucja za mieszkanie ile wynosi",
            "Zabłocie tramwaj dojazd do rynku",
            "internet światłowód Kraków Podgórze",
            "north facing room for editing desk",
            "acoustic panels rented flat no drilling",
            "koszt przeprowadzki Kraków",
        ],
        pages: "otodom.pl/pl/wyniki/wynajem/mieszkanie/krakow|Mieszkania na wynajem Kraków – ogłoszenia
otodom.pl/pl/oferta/podgorze-2-pokoje-balkon|2 pokoje z balkonem, Stare Podgórze, 46 m², od stycznia
otodom.pl/pl/oferta/zablocie-loft|Loft na Zabłociu, 52 m², wysokie okna od północy, miejsce na duże biurko, piwnica i rower w cenie
olx.pl/nieruchomosci/mieszkania/wynajem/krakow|Wynajem mieszkań Kraków
olx.pl/d/oferta/kazimierz-kawalerka|Kawalerka Kazimierz, bez prowizji
morizon.pl/mieszkania/krakow/podgorze|Mieszkania Podgórze – oferty
gratka.pl/nieruchomosci/mieszkania/krakow|Gratka: mieszkania do wynajęcia
google.com/maps/place/Podgorze|Podgórze – mapa
google.com/maps/dir/Zablocie/Rynek|Zabłocie → Rynek Główny, 17 min
jakdojade.pl/krakow/trasa|Jak dojechać – Kraków
mpk.krakow.pl/rozklady|Rozkłady jazdy MPK
prawo.example.org/najem-okazjonalny|Najem okazjonalny krok po kroku
prawo.example.org/kaucja|Kaucja: ile, kiedy i jak ją odzyskać
orange.pl/swiatlowod|Światłowód – sprawdź adres
castorama.pl/panele-akustyczne|Panele akustyczne – Castorama
ikea.com/pl/pl/cat/biurka|Biurka i stoły do pracy – IKEA
ikea.com/pl/pl/cat/regaly|Regały – IKEA
leroymerlin.pl/zaslony-akustyczne|Zasłony akustyczne
clicktrans.pl/przeprowadzki|Przeprowadzki Kraków – porównaj oferty
numbeo.com/cost-of-living/in/Krakow|Cost of Living in Krakow
olx.pl/d/oferta/biurko-regulowane|Biurko z regulacją wysokości, jak nowe
otodom.pl/pl/oferta/debniki-ogrod|Dębniki, parter z ogródkiem",
    },
    Subject {
        workspace: "Tidepool: export crashes on long clips",
        span: (12, 0),
        searches: &[
            "rust ffmpeg muxer pts overflow",
            "av_interleaved_write_frame invalid argument long video",
            "mov atom faststart file larger than 4gb",
            "tokio bounded channel backpressure encoder",
            "heaptrack rust memory growth",
            "timebase rational rounding drift 29.97",
            "cargo bisect regression",
            "ffmpeg co64 vs stco",
        ],
        pages: "github.com/tidepool-dev/tidepool/issues/214|Export crashes on clips longer than 2 h 46 min · Issue #214 · tidepool
github.com/tidepool-dev/tidepool/pull/219|Keep timestamps in 64 bits through the muxer · Pull Request #219
github.com/tidepool-dev/tidepool|tidepool: batch export for long recordings
github.com/tidepool-dev/tidepool/actions|Actions · tidepool
docs.rs/ffmpeg-next|ffmpeg_next – Rust
docs.rs/tokio/latest/tokio/sync/mpsc|tokio::sync::mpsc – Rust
ffmpeg.org/doxygen/trunk/group__lavf__encoding.html|FFmpeg: Muxing
trac.ffmpeg.org/wiki/Encode/H.264|H.264 Video Encoding Guide
stackoverflow.com/questions/pts-dts-overflow|Why does my PTS wrap after a few hours?
stackoverflow.com/questions/faststart-4gb|faststart fails when the file passes 4 GB
developer.apple.com/documentation/quicktime-file-format|QuickTime File Format
doc.rust-lang.org/std/primitive.i64.html|i64 – Rust
crates.io/crates/rusty_ffmpeg|rusty_ffmpeg
users.rust-lang.org/t/encoder-backpressure|Backpressure between a decoder and a slow encoder",
    },
    Subject {
        workspace: "Japan in April",
        span: (19, 3),
        searches: &[
            "tokyo to kyoto shinkansen price april",
            "japan rail pass worth it 2027",
            "cherry blossom forecast 2027",
            "kyoto ryokan with onsen quiet",
            "WAW to HND flights april",
            "ceramics town japan day trip from kyoto",
            "shigaraki pottery how to get there",
            "eSIM japan 14 days",
            "what to pack japan april",
            "kanazawa 2 days itinerary",
        ],
        pages: "japan-guide.com/e/e2011.html|Japan Rail Pass – prices and where it pays off
japan-guide.com/e/e2158.html|Kyoto Travel Guide
japan-guide.com/e/e3900.html|Kyoto: where to see cherry blossoms
japan-guide.com/e/e5800.html|Kanazawa Travel Guide
japanrailpass.net/en|JAPAN RAIL PASS
smart-ex.jp/en|Shinkansen reservations
jnto.go.jp|日本政府観光局 - 公式観光情報
e-shigaraki.org|信楽焼の里へ - 窯元散策マップと陶芸体験のご案内
shigaraki-sccp.jp|滋賀県立陶芸の森
booking.com/searchresults.html?ss=Kyoto|Kyoto: hotels and ryokan
booking.com/hotel/jp/ryokan-gion|Ryokan near Gion with private bath
google.com/travel/flights|Flights from Warsaw to Tokyo
lot.com/pl/pl/tokio|Loty do Tokio – LOT
skyscanner.pl/transport/loty/waw/tyoa|Tanie loty Warszawa – Tokio
jma.go.jp/bosai/forecast|気象庁 天気予報
tenki.jp/sakura|桜開花予想 2027
japan.travel/en/destinations/kansai|Kansai: a route for two weeks
ubigi.com/japan-esim|eSIM for Japan
en.wikipedia.org/wiki/Shigaraki_ware|Shigaraki ware
en.wikipedia.org/wiki/Fushimi_Inari-taisha|Fushimi Inari-taisha
youtube.com/watch?v=kyoto-early|Kyoto before eight in the morning
reddit.com/r/JapanTravel/april|r/JapanTravel: two weeks in April, is this too much?
google.com/maps/d/japan-2027|Japan, April 2027 – saved places
gov.pl/web/dyplomacja/japonia|Japonia – informacje dla podróżujących",
    },
    Subject {
        workspace: "Farbkorrektur course",
        span: (25, 4),
        searches: &[
            "was ist der unterschied farbkorrektur und color grading",
            "waveform vs vectorscope erklärung",
            "rec709 gamma 2.4 oder 2.2",
            "hauttöne vectorscope linie",
            "lut anwenden vor oder nach korrektur",
            "color management node tree",
            "deutsch b1 fachbegriffe videoschnitt",
        ],
        pages: "lernen.example.de/farbkorrektur|Grundlagen der Farbkorrektur: Lektion 1 von 12
lernen.example.de/farbkorrektur/waveform|Wie man eine Waveform liest, ohne sich von den schönen Farben auf dem Vorschaumonitor täuschen zu lassen
lernen.example.de/farbkorrektur/hauttoene|Hauttöne richtig treffen
lernen.example.de/farbkorrektur/uebung-3|Übung 3: Zwei Kameras angleichen
de.wikipedia.org/wiki/Farbkorrektur|Farbkorrektur – Wikipedia
de.wikipedia.org/wiki/Vektorskop|Vektorskop – Wikipedia
youtube.com/watch?v=scopes-de|Messinstrumente in Resolve verständlich erklärt
slashcam.de/artikel/rec709|Rec.709 und Gamma: was auf dem Monitor ankommt
film-tv-video.de/grading|Grading am kalibrierten Monitor
mixinglight.com/scopes|Reading scopes without staring at them
blackmagicdesign.com/products/davinciresolve/training|DaVinci Resolve Training
leo.org/german-english/schnitt|Schnitt – LEO Wörterbuch
dwds.de/wb/Gradation|Gradation – DWDS
calibrite.com/display|Monitor calibration
kurs.example.de/zertifikat|Abschlussprüfung und Zertifikat
kurs.example.de/forum|Forum: meine Hauttöne sehen grün aus",
    },
    Subject {
        workspace: "A lighter camera",
        span: (16, 6),
        searches: &[
            "sony zv-e1 vs fx30 documentary",
            "lumix s9 overheating",
            "używany aparat gwarancja",
            "compact cinema camera 2026",
            "ibis walking footage comparison",
        ],
        pages: "dpreview.com/reviews/zve1-vs-fx30|ZV-E1 or FX30 for one person with no crew
x-kom.pl/g-8/c/aparaty|Aparaty bezlusterkowe – x-kom
morele.net/kategoria/aparaty|Aparaty cyfrowe – Morele
allegro.pl/kategoria/aparaty-uzywane|Aparaty używane – Allegro
empik.com/elektronika/aparaty|Aparaty – Empik
panasonic.com/global/lumix|LUMIX
sony.com/en/cameras|Interchangeable-lens cameras
youtube.com/watch?v=ibis-walk|Walking test: five small cameras
reddit.com/r/SonyAlpha/fx30|FX30 after a year of weddings",
    },
    Subject {
        workspace: "Dad turns 60",
        span: (14, 2),
        searches: &[
            "prezent na 60 urodziny taty który łowi ryby",
            "restauracja Tarnów sala na 20 osób",
            "stare kasety vhs zgrywanie Kraków",
            "tort 60 urodziny Tarnów",
        ],
        pages: "allegro.pl/kategoria/wedkarstwo|Wędkarstwo – Allegro
decathlon.pl/c/wedkarstwo|Sprzęt wędkarski – Decathlon
ceneo.pl/wedki|Wędki – porównanie cen
tripadvisor.com/Restaurants-Tarnow|Restauracje w Tarnowie
digitalizacja.example.org|Zgrywanie kaset VHS na pendrive, odbiór w Krakowie
empik.com/foto/album|Fotoalbum z własnych zdjęć
cukiernia.example.org|Torty na zamówienie, Tarnów",
    },
    Subject {
        workspace: "Invoices and tax",
        span: (20, 2),
        searches: &[
            "ryczałt montaż filmów stawka",
            "faktura dla klienta z Niemiec odwrotne obciążenie",
            "VAT-UE kiedy złożyć",
            "ksef od kiedy obowiązkowy",
        ],
        pages: "podatki.gov.pl/ryczalt|Ryczałt od przychodów ewidencjonowanych
podatki.gov.pl/ksef|Krajowy System e-Faktur
biznes.gov.pl/pl/portal/faktura|Jak wystawić fakturę
ec.europa.eu/taxation_customs/vies|VIES VAT number validation
nbp.pl/kursy|Kursy walut NBP
ksiegowa.example.org/odwrotne-obciazenie|Odwrotne obciążenie przy usługach dla firm z UE",
    },
    Subject {
        workspace: "Balcony garden",
        span: (9, 5),
        searches: &[
            "zioła na balkon północny",
            "olive tree overwintering balcony",
            "kiedy siać pomidory koktajlowe",
        ],
        pages: "castorama.pl/ogrod/balkon|Balkon i taras – Castorama
leroymerlin.pl/donice|Donice balkonowe
rhs.org.uk/plants/olive|How to grow olives
poradnik.example.org/balkon-polnocny|Co rośnie w cieniu",
    },
    Subject {
        workspace: "Running again",
        span: (11, 3),
        searches: &[
            "5k plan after a long break",
            "buty do biegania zimą Kraków",
            "parkrun Kraków Błonia",
        ],
        pages: "parkrun.pl/krakow|parkrun Kraków
decathlon.pl/c/bieganie|Bieganie – Decathlon
nhs.uk/live-well/exercise/couch-to-5k|Couch to 5K running plan
strava.com/routes/blonia|Błonia loop, 3.6 km",
    },
    Subject {
        workspace: "Reading",
        span: (28, 8),
        searches: &["Susan Sontag on photography polish edition"],
        pages: "lubimyczytac.pl/ksiazka/o-fotografii|O fotografii – Susan Sontag
empik.com/walter-murch|In the Blink of an Eye – Walter Murch",
    },
    Subject {
        workspace: "Lamp over the desk",
        span: (6, 6),
        searches: &["lampa biurkowa wysokie CRI"],
        pages: "ikea.com/pl/pl/cat/lampy-biurkowe|Lampy biurkowe – IKEA
allegro.pl/kategoria/lampy-cri95|Lampy o wysokim CRI
benq.eu/en-eu/lighting/monitor-light|ScreenBar monitor light",
    },
];

/// Asked on any day, about nothing that has a workspace.
pub const EVERYDAY: &[&str] = &[
    "pogoda Kraków",
    "pogoda Kraków jutro",
    "eur to pln",
    "usd pln",
    "150 eur in pln",
    "smog Kraków dzisiaj",
    "przepis na żurek",
    "przepis na pierogi ruskie",
    "who won the ski jumping yesterday",
    "tramwaj 24 rozkład",
    "paczkomat najbliższy",
    "godziny otwarcia castorama zakopiańska",
    "how long to boil an egg soft",
    "time in tokyo",
    "what does 'sfumato' mean",
    "weihnachtsmarkt wien öffnungszeiten",
    "kino pod baranami repertuar",
    "keyboard shortcut screenshot part of screen mac",
    "compress video without losing quality",
    "how to get wax out of a tablecloth",
    "święta 2027 dni wolne",
    "zmiana czasu 2027",
    "coffee grinder hand burr review",
    "latest rust release",
    "sourdough starter smells like acetone",
    "14 days from today",
];

/// Where the days' searches and pages land when they are not of a workspace.
pub const DAILY: &str = "news.ycombinator.com|Hacker News
tvn24.pl|TVN24 – Wiadomości z kraju i ze świata
wyborcza.pl|Wyborcza.pl
spiegel.de|DER SPIEGEL – Nachrichten aus Deutschland und der Welt
youtube.com/feed/subscriptions|Subscriptions – YouTube
mail.google.com|Inbox – Mail
calendar.google.com|Calendar
allegro.pl|Allegro – zakupy online
github.com/notifications|Notifications – GitHub
pogoda.onet.pl/prognoza-pogody/krakow|Pogoda Kraków
reddit.com/r/krakow|r/krakow
theverge.com|The Verge
bankier.pl/waluty|Kursy walut – Bankier.pl
kwestiasmaku.com/przepis/zurek|Żurek – Kwestia Smaku";

/// Words a result's line is put together from.
pub const SAYS: &[&str] = &[
    "A practical walk through the whole thing, with the parts that usually go wrong.",
    "Updated this winter with current prices and a short comparison.",
    "Krótko i konkretnie: na co zwrócić uwagę przed decyzją.",
    "Examples, settings and a few photographs from real use.",
    "Ein ausführlicher Überblick mit Beispielen aus der Praxis.",
    "Questions people ask most, answered in plain words.",
    "What changed this year, and what still holds.",
    "Zestawienie ofert i opinii z ostatnich tygodni.",
];

/// The lists their tasks stand in: name, what it says of itself, headings.
pub const LISTS: &[(&str, &str, &[&str])] = &[
    (
        "Pottery studio film",
        "Eight minutes, delivered to Halina by 22 January.",
        &["Shooting", "Edit", "Sound and grade"],
    ),
    (
        "Move",
        "Out of Krowodrza by the end of February.",
        &["Looking", "Moving"],
    ),
    ("Tidepool", "", &["Release 0.9"]),
    (
        "Japan",
        "3–17 April. Osaka in, Tokyo out.",
        &["Book", "Before leaving"],
    ),
    ("Course", "", &[]),
    ("Studio admin", "", &[]),
    ("Home", "", &[]),
];

/// `title | list | written days ago | due, days from today | time | done days ago | marks`
///
/// Marks: `!`..`!!!!` how much it matters, `daily` `weekly` `monthly` it
/// comes again, `h:Name` its heading, `s:2/4` steps done, `m:30` minutes,
/// `doing`, `waiting`, `someday`, `#label`, `agent`.
pub const TASKS: &str = "
Film the throwing of the tall vase | 0 | 26 | -19 | 09:00 | 19 | h:Shooting m:180
Record Halina's interview | 0 | 25 | -17 | 11:00 | 17 | h:Shooting !!! m:90
Record room tone in the kiln room | 0 | 24 | -17 | | 17 | h:Shooting
Back up both cards to two disks | 0 | 24 | -17 | | 17 | h:Shooting !!!
Film the glaze buckets and the shelf of failures | 0 | 16 | -10 | 10:00 | 10 | h:Shooting
Kiln opening, sunrise | 0 | 15 | -9 | 07:00 | 9 | h:Shooting !!!! m:120
Pick the cello piece | 0 | 20 | -6 | | 5 | h:Sound_and_grade
Log the interview and mark the good lines | 0 | 16 | -8 | | 7 | h:Edit s:3/3 m:150
Rough cut, first three minutes | 0 | 12 | -2 | | 2 | h:Edit !!! m:240
Send Halina the rough cut | 0 | 6 | -1 | 17:00 | | h:Edit !!! #review
Cut the middle: fire and waiting | 0 | 6 | 0 | 13:00 | | h:Edit !! s:2/5 m:180 doing
Ask about music rights in writing | 0 | 8 | 1 | | | h:Sound_and_grade !!
Clean the interview audio | 0 | 8 | 2 | | | h:Sound_and_grade m:60
Grade the workshop scenes warm, not orange | 0 | 7 | 5 | | | h:Sound_and_grade s:0/4
Title card and end credits | 0 | 7 | 9 | | | h:Edit
Deliver the film to the studio, with a short vertical version for their shop window and captions in Polish and English | 0 | 21 | 24 | 12:00 | | h:Edit !!!!
Submit to the short film open call | 0 | 9 | 33 | | | #festival
View the flat on Kalwaryjska | 1 | 8 | -5 | 18:00 | 5 | h:Looking m:45
Ask the Zabłocie landlord about the heating bill | 1 | 6 | -2 | | 2 | h:Looking
View the loft in Zabłocie | 1 | 5 | 0 | 17:30 | | h:Looking !!! m:45
Check fibre at both addresses | 1 | 5 | 1 | | | h:Looking
Read the lease draft carefully | 1 | 2 | 2 | | | h:Looking !!!! agent
Give notice on the current flat | 1 | 14 | 30 | | | h:Moving !!!
Get three quotes for the move | 1 | 9 | 20 | | | h:Moving s:1/3
Measure the desk and the shelves | 1 | 4 | | | | h:Moving someday
Reproduce the crash with a three hour file | 2 | 12 | -11 | | 11 | !!! h:Release_0.9
Bisect to the bad commit | 2 | 11 | -9 | | 9 | h:Release_0.9
Review the 64-bit timestamp fix | 2 | 4 | 0 | 11:30 | | h:Release_0.9 !!! m:40
Add a test with a synthetic long stream | 2 | 4 | 1 | | | h:Release_0.9
Write the 0.9 release notes | 2 | 4 | 4 | | | h:Release_0.9
Answer Piotr about the Windows build | 2 | 3 | -1 | | |
Triage new issues | 2 | 29 | 3 | | | weekly
Update dependencies | 2 | 29 | 12 | | | monthly
Book the flights | 3 | 19 | -12 | | 12 | h:Book !!!
Book the ryokan in Kyoto | 3 | 12 | -3 | | 3 | h:Book
Hold the Kanazawa hotel | 3 | 6 | 4 | | | h:Book waiting
Decide about the rail pass | 3 | 10 | 8 | | | h:Book
Renew the passport | 3 | 18 | -4 | 08:30 | 4 | h:Before_leaving !!!!
Order yen at the bank | 3 | 5 | 80 | | | h:Before_leaving
Ask Ania to water the plants | 3 | 3 | | | | h:Before_leaving someday
Make a map of kilns in Shigaraki | 3 | 8 | | | | someday
Lektion 3 und die Übung | 4 | 18 | -14 | 20:00 | 14 | m:60
Lektion 4 | 4 | 14 | -7 | 20:00 | 7 | m:60
Lektion 5: Hauttöne | 4 | 9 | -1 | 20:00 | | m:60
Lektion 6 | 4 | 4 | 6 | 20:00 | | m:60
Calibrate the second monitor | 4 | 20 | -12 | | 12 |
Send the December invoices | 5 | 7 | 0 | | | !!! monthly
Chase the unpaid invoice from the agency | 5 | 11 | -3 | | | !!
Scan receipts | 5 | 29 | -1 | | | weekly
File VAT-UE | 5 | 6 | 27 | | | !!!
Talk to the accountant about ryczałt | 5 | 13 | -6 | 14:00 | 6 | m:30
Renew the domain | 5 | 2 | 13 | | |
Back up the working disk | 5 | 29 | 0 | | | daily
Water the olive tree | 6 | 28 | 2 | | | weekly
Buy a present for Dad | 6 | 14 | -4 | | 4 | !!!
Book the table in Tarnów | 6 | 14 | -8 | | 8 |
Get the VHS tapes transferred | 6 | 13 | 0 | | | s:2/3 waiting
Order the cake | 6 | 10 | 4 | | |
Dentist | 6 | 16 | 9 | 09:00 | | m:45
Run 3 km | 6 | 11 | 0 | 07:30 | 0 | daily
Return the parcel | 6 | 3 | -2 | | |
Call Mum | 6 | 29 | 3 | 19:00 | | weekly
Winter tyres | 6 | 27 | -22 | | 22 |
Pay the electricity | 6 | 9 | -5 | | 5 | monthly
Fix the bathroom tap | 6 | 22 | | | | someday
Look at trains to Zakopane | 6 | 7 | | | | someday
Find a frame for the print | 6 | 15 | | | |
Reply to the wedding couple: they want the whole ceremony in one piece and the speeches separately | - | 1 | 0 | | |
Ask Leon whether he still wants the trailer | - | 1 | | | |
An idea: a film only of hands | - | 4 | | | |
New SD cards | - | 2 | | | |
Sort the photos from Tarnów | - | 0 | | | |
";

/// More that was done, to fill out a month.
pub const DONE: &[&str] = &[
    "Reply to Halina",
    "Charge all batteries",
    "Format cards",
    "Buy gaffer tape",
    "Return the borrowed tripod",
    "Send the quote to the agency",
    "Update the portfolio page",
    "Clean the sensor",
    "Merge the small fix",
    "Answer the forum question",
    "Pick up the parcel",
    "Buy coffee",
    "Post the invoice",
    "Label the drives",
    "Export stills for the studio",
    "Confirm Thursday with the studio",
    "Read the contract",
    "Water the herbs",
    "Take the bike in",
    "Print the lease",
    "Ring the bank",
    "Order a lens cap",
];

pub const NOTES: &[&str] = &[
    "Pierogi: 500 g flour, one egg, warm water",
    "Halina: glazes are on the north shelf, do not move the blue bucket",
    "Wi-Fi at the studio is on the card by the door",
    "Dentist, Thursday 8:15, ul. Józefińska, bring the old X-ray",
    "# Cake for Saturday\nPoppy seed, not the chocolate one. Twelve people. Candles are in the hall drawer.",
    "# Questions for the landlord\n- Who pays when the boiler fails?\n- May the desk wall be painted?\n- Is the cellar ours?\n- How long is the notice, both ways?",
    "# Running, week four\nMonday 4 km easy. Wednesday six times two minutes. Saturday 7 km along the river, no watch.\n\nThe left knee was quiet all week.",
    "# Film: the one sentence\nA woman who has thrown pots for thirty years still cannot know what the kiln will give back.",
    "# Questions for Halina\n1. When did the first pot survive?\n2. What do you do with the failures?\n3. Who taught you to wait?\n4. What does opening the kiln feel like now?\n5. Is there one you could not sell?",
    "# Shot list, kiln morning\n- [x] Door before anything moves\n- [x] Her hands on the latch\n- [x] Heat haze, long lens\n- [x] First shelf, slow push\n- [ ] A pot ticking as it cools\n- [ ] The one that cracked\n- [ ] Coffee going cold on the step",
    "# Sound we still need\nThe wheel slowing down, with no voice over it. Water in the bucket. The kiln door. Thirty seconds of the yard.",
    "# Music\nThe slow movement from the second suite. Ask about the recording's rights, not only the piece's.\n\n> Silence until the door opens.",
    "# Film structure v2\n## Cold open\nThe door, the heat, no title yet.\n## Morning\nClay is cut and weighed. She does not speak.\n## The wheel\nTall vase from start to the collapse, then again.\n## Fire\nTime-lapse of the night, one line from the interview.\n## Opening\nBack to the door. This time we see inside.\n## After\nWhat is sold, what is kept, what is broken.\nTITLE",
    "# Loft in Zabłocie\n2900 + 450 czynsz, deposit one month\n- north window, 3.2 m ceiling\n- no lift, third floor\n- landlord lives in Warsaw\nPICTURE",
    "# Flat on Kalwaryjska\nNoisy at six when the trams start. Kitchen is tiny. No.",
    "# Flats, side by side\n**Zabłocie**: light, desk fits, 17 minutes to the Rynek.\n**Dębniki**: garden, damp smell in the hall.\n**Stare Podgórze**: best street, smallest room.\n\nLean Zabłocie unless the heating bill is silly.",
    "# Questions before signing\n- [ ] Who pays for repairs under 200 zł?\n- [ ] Notice period both ways\n- [ ] Can the bike stay in the hall?\n- [ ] Is the meter in the flat?",
    "# Long file crash\nHappens only past 2 h 46 min at 100 fps timebase: the muxer keeps pts in 32 bits somewhere.\n\n1. `ffprobe -show_packets` shows a negative pts at packet 1073741\n2. Bisect points at the timebase change\n3. Fix: carry `i64` through, convert once at the boundary",
    "# Release 0.9\n- long exports\n- progress that does not jump backwards\n- Windows: paths with spaces\n- drop the old preset format (say so loudly)",
    "# Japan, rough plan\n## Osaka, 3–5 April\n## Kyoto, 5–10 April\nOne day Shigaraki. Early morning Fushimi.\n## Kanazawa, 10–12 April\n## Tokyo, 12–17 April\nPICTURE",
    "# 持ち物\n変換プラグ、薄手の上着、歩きやすい靴、常備薬",
    "# Words for the trip\nすみません – excuse me\nお会計 – the bill\n窯元 – a pottery\nこれをください – this one, please",
    "# Gifts to bring back\nHalina: a small guinomi. Dad: fishing flies. Ania: that paper.",
    "# Kurs: Notizen\n**Waveform** zeigt Helligkeit, **Vectorscope** Farbe.\nHauttöne liegen auf der Linie zwischen Rot und Gelb, egal wie hell die Haut ist.\n\nErst korrigieren, dann gestalten.",
    "# Übung 3\nZwei Kameras angleichen: Schwarzwert zuerst, dann Weißabgleich, dann Sättigung. Nicht nach Gefühl vor dem dritten Schritt.\nPICTURE",
    "# Camera, honestly\nThe old one still works. What hurts is its weight on the second hour and the fan.",
    "# Dad at 60\nTable for 14, Saturday 16 January.\n- [x] table\n- [x] present\n- [ ] tapes\n- [ ] cake\n- [ ] print the 1989 photo large",
    "# Speech\nHe taught me to wait for a float to move. I edit films now, so I suppose it worked.",
    "# Invoices, December\n| Client | Sum | Paid |\n|---|---|---|\n| Studio | 4 500 zł | half |\n| Agency | 7 200 zł | no |\n| Wedding | 3 000 zł | yes |",
    "# Balcony, spring\nMint in its own pot. Tomatoes only if the new balcony faces south.",
    "# Running\nThree times a week, slow enough to talk. Błonia when the air is under 50.",
    "# Reading\n- *O fotografii*, Sontag\n- *In the Blink of an Eye*, again\n- the long piece about kilns that Leon sent",
    "Leon: trailer only if it can be done before the 15th",
    "The blue hour here is 16:05 this week",
    "# A film only of hands\nPotter, baker, bike mechanic, nurse. No faces. No words for the first minute.",
    "# Wedding, what they asked\nCeremony uncut. Speeches as their own file. No drone footage in the church.",
    "Gas meter 004182",
    "# Lamp\nCRI above 95, 4000 K, must not shine into the monitor.",
    "# Things the studio could use\nA page with their classes. A short video for the window. Better photos of the glazes.",
];

/// Longer than three screens: the whole interview, roughly.
pub const INTERVIEW_HEAD: &str = "# Interview with Halina, rough transcript\nRecorded in the studio, second morning. Times are from card two.\nPICTURE\n";
pub const INTERVIEW: &[(&str, &str)] = &[
    ("When did you start?", "Late. I was thirty one and I had a job in an office with a window onto a wall. A friend took me to a class and I made something so heavy you could not lift it with one hand. I kept it. It is by the door."),
    ("What is the hardest part to teach?", "Stopping. Everybody touches it one more time. The clay remembers every time you touch it, and it tells you in the fire."),
    ("Do you still lose pots?", "Every firing. If I lose none I think I was afraid and put nothing interesting in."),
    ("What do you listen for?", "When it cools it ticks. A good tick is dry and short. There is another one, longer, and then you know before you see it."),
    ("Why wood, when gas is easier?", "Easier for whom? The ash lands where it wants. I could not draw that."),
    ("Who buys them?", "People who come back. A man buys one bowl every December and will not say what he did with the last one."),
    ("Would you do it again?", "I would start at thirty. One year earlier. No more than that."),
];

/// What they asked the agent: how it was left (a answered, w waits for them,
/// f failed, r still at it), the subject or `-`, days ago, their words, and
/// what it answered or asks. A question is followed by the answers it offers.
pub const ASKED: &str = "
a|0|26|Find short films about craft that hold one shot for a long time|Three worth watching. The first holds on the hands for ninety seconds and never cuts to a face. The second uses the sound of the wheel instead of music. The third is the closest to what you described: one window, one morning, no words until minute four.
a|0|21|Compare wireless microphones I can hide under an apron|The small clip-on pair is the one to take: it weighs thirty grams, records a backup on the transmitter and does not rustle against canvas. The cheaper set drops out behind the kiln wall, which two reviewers mention.
a|0|12|What frame rate do I need for the kiln opening in slow motion|Shoot at 100 frames a second and play at 25. That is four times slower, which is enough to see the heat move without making the hands look strange. Keep the shutter at 1/200.
w|0|1|Book the screening room for the premiere|Which evening should I ask about?|Friday 15 January/Saturday 16 January/Either one
a|1|19|Which districts in Kraków are quiet and under twenty minutes from the centre|Zabłocie, Dębniki and the upper part of Podgórze. Zabłocie has the best trams, Dębniki the most green, and upper Podgórze the lowest rents of the three.
a|1|8|Read this lease and tell me what to ask before signing|Ask three things: who pays for the yearly boiler check, what happens to the deposit if you leave after twelve months, and whether the rent can be raised more than once a year. The notice period is one month for them and three for you.
w|1|2|Write to the landlord about the loft|Should I say you can move in from February?|From 1 February/From 1 March/Ask them first
a|2|11|Why would an mp4 muxer overflow its timestamps after 37 minutes|With a 90 kHz time base a signed 32 bit counter runs out after about six and a half hours, but a microsecond base runs out after 35 minutes and 47 seconds. That matches your crash. Keep timestamps in 64 bits until they are written and switch the box to version 1.
a|2|6|Is there a known issue in the decoder for files over 4 GB|Yes, an old one, fixed two releases ago: the offsets table was written with 32 bit entries. You are on a newer version, so look at your own seek code first.
f|2|3|Reproduce the crash from the report on the tracker|
r|2|0|Go through the open issues and group the ones about export|
a|3|17|Plan ten days in Japan in April without rushing|Four nights in Tokyo, one in Hakone, three in Kyoto and two in Naoshima. It is three moves in ten days, and the only early train is the one to Naoshima. Book Hakone first: the small inns fill in January.
a|3|9|Is the rail pass worth it for that route|No. Single tickets come to about a third less than the seven day pass for your three long legs. It would pay off only if you added Hiroshima.
w|3|2|Find a place to stay in Kyoto for four nights|How much may a night cost?|Up to 400 zł/Up to 700 zł/Whatever is right
a|4|22|Explain the difference between a LUT and a colour space transform|A transform is arithmetic between two known spaces and can be reversed. A LUT is a table of answers someone computed once, and it guesses between the entries. Use the transform to get into your working space and a LUT only for a look.
a|5|14|Compare the two small cameras for documentary work|The newer one focuses better in low light and records longer before warming up. The older one costs 2 900 zł less and takes the batteries you own. For the studio, with its one window, the difference in light is what you would notice.
f|5|7|Watch the price of the camera body and tell me when it drops|
a|6|13|Ideas for a sixtieth birthday for someone who restores radios|A day at the technology museum with the curator of the radio collection, a proper bench magnifier, or a printed book of the family's old photographs of his workshop. The last one is the one he cannot buy himself.
w|6|4|Order the cake for Saturday|Which one should I order?|Poppy seed/Cheesecake/Chocolate, as last year
a|7|18|What can a freelance editor write off for a home studio|The share of rent and electricity that matches the room, equipment over 10 000 zł through depreciation and under it at once, and software as it is paid. Keep the floor plan you used to work out the share.
a|8|8|Which herbs survive on a north facing balcony in winter|Chives, parsley and winter savory will stand it. Basil will not. Wrap the pots rather than the plants, and water only when it is above freezing.
a|10|10|How do I get back to running without hurting my knee|Three times a week, a walk and run mix for four weeks, and stop at the first sharp pain rather than the dull one. Add the two hip exercises: they matter more than the shoes.
f|11|5|Check whether the desk lamp is in stock in Kraków|
r|-|0|Collect this month's invoices from my mail into one list|
a|-|24|What is the difference between an umowa o dzieło and a zlecenie|A contract for a work is paid for the finished thing and carries no social contributions. A contract of mandate is paid for the doing, and usually does.
";
