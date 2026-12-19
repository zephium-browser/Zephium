// The lead variations share a language lookup, including regional variants.
// The markers are expanded in one pass so option names are always literal.
fn phrases(language: &str) -> [&'static str; 4] {
    match language {
        "zh-TW" | "zh-Hant" => [
            "比 @（#）多 ~。",
            "比 @（#）少 ~。",
            "結果相同，都是 ~。",
            "這些頁面沒有提供足夠的資料來比較。",
        ],
        _ => match language.split(['-', '_']).next().unwrap_or("") {
            "ar" => [
                "النتيجة أعلى من @ (#) بمقدار ~.",
                "النتيجة أقل من @ (#) بمقدار ~.",
                "النتيجة متساوية عند ~.",
                "لا تتضمن الصفحات معلومات كافية للمقارنة.",
            ],
            "bg" => [
                "Това е с ~ повече от @ (#).",
                "Това е с ~ по-малко от @ (#).",
                "Резултатът е еднакъв (~).",
                "Страниците не дават достатъчно данни за сравнение.",
            ],
            "bn" => [
                "এটি @ (#) থেকে ~ বেশি।",
                "এটি @ (#) থেকে ~ কম।",
                "ফলাফল সমান (~)।",
                "তুলনা করার মতো পর্যাপ্ত তথ্য পৃষ্ঠাগুলিতে নেই।",
            ],
            "ca" => [
                "Són ~ més que @ (#).",
                "Són ~ menys que @ (#).",
                "El resultat és el mateix (~).",
                "Les pàgines no donen prou dades per comparar.",
            ],
            "cs" => [
                "Je to o ~ více než u @ (#).",
                "Je to o ~ méně než u @ (#).",
                "Výsledek je stejný (~).",
                "Na stránkách není dost údajů pro srovnání.",
            ],
            "da" => [
                "Det er ~ mere end @ (#).",
                "Det er ~ mindre end @ (#).",
                "Resultatet er det samme (~).",
                "Siderne giver ikke nok oplysninger til en sammenligning.",
            ],
            "de" => [
                "Das sind ~ mehr als bei @ (#).",
                "Das sind ~ weniger als bei @ (#).",
                "Das Ergebnis ist gleich (~).",
                "Die Seiten liefern zu wenige Angaben für einen Vergleich.",
            ],
            "el" => [
                "Είναι ~ περισσότερο από @ (#).",
                "Είναι ~ λιγότερο από @ (#).",
                "Το αποτέλεσμα είναι ίδιο (~).",
                "Οι σελίδες δεν δίνουν αρκετά στοιχεία για σύγκριση.",
            ],
            "es" => [
                "Son ~ más que en @ (#).",
                "Son ~ menos que en @ (#).",
                "El resultado es el mismo (~).",
                "Las páginas no ofrecen datos suficientes para comparar.",
            ],
            "et" => [
                "Seda on ~ rohkem kui valikul @ (#).",
                "Seda on ~ vähem kui valikul @ (#).",
                "Tulemus on sama (~).",
                "Lehtedel pole võrdlemiseks piisavalt andmeid.",
            ],
            "fa" => [
                "این مقدار ~ بیشتر از @ (#) است.",
                "این مقدار ~ کمتر از @ (#) است.",
                "نتیجه یکسان است (~).",
                "اطلاعات این صفحات برای مقایسه کافی نیست.",
            ],
            "fi" => [
                "Tulos on ~ suurempi kuin vaihtoehdolla @ (#).",
                "Tulos on ~ pienempi kuin vaihtoehdolla @ (#).",
                "Tulos on sama (~).",
                "Sivuilla ei ole riittävästi tietoa vertailuun.",
            ],
            "fil" => [
                "Mas mataas ito nang ~ kaysa sa @ (#).",
                "Mas mababa ito nang ~ kaysa sa @ (#).",
                "Pareho ang resulta (~).",
                "Kulang ang datos sa mga pahina para maihambing ang mga pagpipilian.",
            ],
            "fr" => [
                "C’est ~ de plus que pour @ (#).",
                "C’est ~ de moins que pour @ (#).",
                "Le résultat est identique (~).",
                "Les pages ne donnent pas assez de données pour comparer.",
            ],
            "he" => [
                "זה ~ יותר מאשר אצל @ (#).",
                "זה ~ פחות מאשר אצל @ (#).",
                "התוצאה זהה (~).",
                "אין בדפים מספיק נתונים להשוואה.",
            ],
            "hi" => [
                "यह @ (#) से ~ अधिक है।",
                "यह @ (#) से ~ कम है।",
                "नतीजा समान है (~)।",
                "इन पन्नों में तुलना के लिए पर्याप्त जानकारी नहीं है।",
            ],
            "hr" => [
                "To je ~ više nego za @ (#).",
                "To je ~ manje nego za @ (#).",
                "Rezultat je jednak (~).",
                "Stranice ne daju dovoljno podataka za usporedbu.",
            ],
            "hu" => [
                "Az eredmény ~ értékkel nagyobb, mint a másik lehetőségnél (@, #).",
                "Az eredmény ~ értékkel kisebb, mint a másik lehetőségnél (@, #).",
                "Az eredmény azonos (~).",
                "Az oldalakon nincs elég adat az összehasonlításhoz.",
            ],
            "id" => [
                "Hasilnya ~ lebih tinggi daripada @ (#).",
                "Hasilnya ~ lebih rendah daripada @ (#).",
                "Hasilnya sama (~).",
                "Data di halaman ini tidak cukup untuk membandingkan.",
            ],
            "it" => [
                "Sono ~ in più rispetto a @ (#).",
                "Sono ~ in meno rispetto a @ (#).",
                "Il risultato è lo stesso (~).",
                "Le pagine non offrono dati sufficienti per il confronto.",
            ],
            "ja" => [
                "@（#）より ~ 多いです。",
                "@（#）より ~ 少ないです。",
                "結果は同じです（~）。",
                "比較に必要な情報がページにありません。",
            ],
            "ko" => [
                "@(#)보다 ~ 더 많습니다.",
                "@(#)보다 ~ 더 적습니다.",
                "결과가 같습니다(~).",
                "페이지에 비교할 정보가 충분하지 않습니다.",
            ],
            "lt" => [
                "Tai ~ daugiau nei @ (#).",
                "Tai ~ mažiau nei @ (#).",
                "Rezultatas vienodas (~).",
                "Puslapiuose nepakanka duomenų palyginimui.",
            ],
            "lv" => [
                "Tas ir par ~ vairāk nekā @ (#).",
                "Tas ir par ~ mazāk nekā @ (#).",
                "Rezultāts ir vienāds (~).",
                "Lapās nepietiek datu salīdzināšanai.",
            ],
            "ms" => [
                "Hasilnya ~ lebih tinggi daripada @ (#).",
                "Hasilnya ~ lebih rendah daripada @ (#).",
                "Hasilnya sama (~).",
                "Maklumat pada halaman ini tidak mencukupi untuk perbandingan.",
            ],
            "nb" | "no" => [
                "Det er ~ mer enn @ (#).",
                "Det er ~ mindre enn @ (#).",
                "Resultatet er likt (~).",
                "Sidene gir ikke nok opplysninger til å sammenligne.",
            ],
            "nl" => [
                "Dat is ~ meer dan bij @ (#).",
                "Dat is ~ minder dan bij @ (#).",
                "De uitkomst is gelijk (~).",
                "De pagina’s geven te weinig informatie voor een vergelijking.",
            ],
            "pl" => [
                "To o ~ więcej niż w przypadku @ (#).",
                "To o ~ mniej niż w przypadku @ (#).",
                "Wynik jest taki sam (~).",
                "Na stronach brakuje danych do porównania.",
            ],
            "pt" => [
                "São ~ a mais do que em @ (#).",
                "São ~ a menos do que em @ (#).",
                "O resultado é o mesmo (~).",
                "As páginas não fornecem dados suficientes para comparar.",
            ],
            "ro" => [
                "Rezultatul este cu ~ mai mare decât la @ (#).",
                "Rezultatul este cu ~ mai mic decât la @ (#).",
                "Rezultatul este același (~).",
                "Paginile nu oferă suficiente date pentru comparație.",
            ],
            "ru" => [
                "Это на ~ больше, чем у @ (#).",
                "Это на ~ меньше, чем у @ (#).",
                "Результат одинаковый (~).",
                "На страницах недостаточно данных для сравнения.",
            ],
            "sk" => [
                "Je to o ~ viac ako pri @ (#).",
                "Je to o ~ menej ako pri @ (#).",
                "Výsledok je rovnaký (~).",
                "Na stránkach nie je dosť údajov na porovnanie.",
            ],
            "sl" => [
                "To je ~ več kot pri @ (#).",
                "To je ~ manj kot pri @ (#).",
                "Rezultat je enak (~).",
                "Na straneh ni dovolj podatkov za primerjavo.",
            ],
            "sr" => [
                "То је за ~ више него код @ (#).",
                "То је за ~ мање него код @ (#).",
                "Резултат је исти (~).",
                "На страницама нема довољно података за поређење.",
            ],
            "sv" => [
                "Det är ~ mer än för @ (#).",
                "Det är ~ mindre än för @ (#).",
                "Resultatet är detsamma (~).",
                "Sidorna ger inte tillräckligt med uppgifter för en jämförelse.",
            ],
            "sw" => [
                "Hii ni ~ zaidi ya @ (#).",
                "Hii ni ~ chini ya @ (#).",
                "Matokeo ni sawa (~).",
                "Kurasa hizi hazina taarifa za kutosha kulinganisha.",
            ],
            "ta" => [
                "இது @ (#) விட ~ அதிகம்.",
                "இது @ (#) விட ~ குறைவு.",
                "முடிவு சமம் (~).",
                "ஒப்பிடுவதற்குப் பக்கங்களில் போதிய தகவல் இல்லை.",
            ],
            "te" => [
                "ఇది @ (#) కంటే ~ ఎక్కువ.",
                "ఇది @ (#) కంటే ~ తక్కువ.",
                "ఫలితం సమానం (~).",
                "పోల్చడానికి పేజీలలో తగినంత సమాచారం లేదు.",
            ],
            "th" => [
                "มากกว่า @ (#) อยู่ ~",
                "น้อยกว่า @ (#) อยู่ ~",
                "ผลเท่ากัน (~)",
                "หน้าเหล่านี้มีข้อมูลไม่เพียงพอสำหรับการเปรียบเทียบ",
            ],
            "tr" => [
                "@ (#) ile karşılaştırıldığında ~ daha fazla.",
                "@ (#) ile karşılaştırıldığında ~ daha az.",
                "Sonuç aynı (~).",
                "Sayfalarda karşılaştırma için yeterli bilgi yok.",
            ],
            "uk" => [
                "Це на ~ більше, ніж у @ (#).",
                "Це на ~ менше, ніж у @ (#).",
                "Результат однаковий (~).",
                "На сторінках недостатньо даних для порівняння.",
            ],
            "vi" => [
                "Kết quả cao hơn @ (#) một lượng ~.",
                "Kết quả thấp hơn @ (#) một lượng ~.",
                "Kết quả bằng nhau (~).",
                "Các trang không có đủ dữ liệu để so sánh.",
            ],
            "zh" => [
                "比 @（#）多 ~。",
                "比 @（#）少 ~。",
                "结果相同，都是 ~。",
                "这些页面没有提供足够的数据来比较。",
            ],
            _ => [
                "That’s ~ more than @ (#).",
                "That’s ~ less than @ (#).",
                "The result is the same (~).",
                "The pages don’t give enough information to compare these options.",
            ],
        },
    }
}

pub(super) fn gap(
    language: &str,
    most: bool,
    difference: &str,
    runner: &str,
    other: &str,
) -> String {
    let mut text = String::new();
    for c in phrases(language)[usize::from(!most)].chars() {
        match c {
            '~' => text.push_str(difference),
            '@' => text.push_str(runner),
            '#' => text.push_str(other),
            _ => text.push(c),
        }
    }
    text
}

pub(in crate::workspace::answer) fn tie(language: &str, amount: &str) -> String {
    phrases(language)[2].replace('~', amount)
}

pub(crate) fn unknown(language: &str) -> &'static str {
    phrases(language)[3]
}

pub(super) fn no_match(language: &str) -> &'static str {
    match language.split(['-', '_']).next().unwrap_or("") {
        "ar" => "لا ينطبق أي من الخيارات على هذه الشروط.",
        "bg" => "Няма подходящ вариант.",
        "bn" => "কোনো বিকল্পই শর্ত পূরণ করে না।",
        "ca" => "Cap opció compleix les condicions.",
        "cs" => "Žádná možnost nesplňuje podmínky.",
        "da" => "Ingen af mulighederne opfylder kravene.",
        "de" => "Keine der Optionen erfüllt diese Bedingungen.",
        "el" => "Καμία επιλογή δεν πληροί τις προϋποθέσεις.",
        "es" => "Ninguna opción cumple estas condiciones.",
        "et" => "Ükski valik ei vasta tingimustele.",
        "fa" => "هیچ گزینه‌ای با این شرایط سازگار نیست.",
        "fi" => "Mikään vaihtoehto ei täytä ehtoja.",
        "fil" => "Walang pagpipiliang tumutugon sa mga kundisyon.",
        "fr" => "Aucune option ne remplit ces conditions.",
        "he" => "אף אפשרות לא עומדת בתנאים האלה.",
        "hi" => "कोई भी विकल्प इन शर्तों को पूरा नहीं करता।",
        "hr" => "Nijedna opcija ne zadovoljava uvjete.",
        "hu" => "Egyik lehetőség sem felel meg a feltételeknek.",
        "id" => "Tidak ada pilihan yang memenuhi syarat.",
        "it" => "Nessuna opzione soddisfa queste condizioni.",
        "ja" => "条件を満たす選択肢はありません。",
        "ko" => "조건을 충족하는 선택지가 없습니다.",
        "lt" => "Nė vienas variantas neatitinka sąlygų.",
        "lv" => "Neviens variants neatbilst nosacījumiem.",
        "ms" => "Tiada pilihan yang memenuhi syarat.",
        "nb" | "no" => "Ingen av alternativene oppfyller kravene.",
        "nl" => "Geen enkele optie voldoet aan deze voorwaarden.",
        "pl" => "Żadna z opcji nie spełnia tych warunków.",
        "pt" => "Nenhuma opção cumpre estas condições.",
        "ro" => "Nicio opțiune nu îndeplinește condițiile.",
        "ru" => "Ни один вариант не отвечает этим условиям.",
        "sk" => "Žiadna možnosť nespĺňa podmienky.",
        "sl" => "Nobena možnost ne izpolnjuje pogojev.",
        "sr" => "Ниједна опција не испуњава услове.",
        "sv" => "Inget alternativ uppfyller kraven.",
        "sw" => "Hakuna chaguo linalotimiza masharti haya.",
        "ta" => "எந்தத் தேர்வும் நிபந்தனைகளைப் பூர்த்தி செய்யவில்லை.",
        "te" => "ఏ ఎంపికా ఈ షరతులను తీర్చదు.",
        "th" => "ไม่มีตัวเลือกที่ตรงตามเงื่อนไข",
        "tr" => "Hiçbir seçenek bu koşulları karşılamıyor.",
        "uk" => "Жоден варіант не відповідає цим умовам.",
        "vi" => "Không có lựa chọn nào đáp ứng điều kiện.",
        "zh" if language == "zh-TW" => "沒有符合條件的選項。",
        "zh" => "没有符合条件的选项。",
        _ => "None of these options meets the current requirements.",
    }
}
