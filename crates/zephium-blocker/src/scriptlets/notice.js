// Whether pressing this refusal answers a question about cookies and nothing else. `name` is what the thing calls itself (its id, class and label), `label` the button's, `before` the text that leads up to the button. A cookie is also something to bake and to sell, so the word alone never is enough: the thing has to be named as a notice or the refusal has to say what it refuses, and the text has to speak of cookies as sites do.
function zephiumPlainRefusal(name, label, before) {
    const refusal = zephiumFolded(label);
    if (!zephiumSpeaksOfCookies(before)) return false;
    // A refusal that names another thing is the answer to another question.
    if (/\b(?:order|invit|request|offer|event|meeting|call|friend|quote|booking|payment|transfer|change|einladung|anfrage|bestell|termin|angebot|commande|demande|pedido|solicitud|convite|richiest|ordine|verzoek|bestelling|zamowien|zaprosz|objednav|pozvan)/.test(refusal)) return false;
    const ALL = /(?:^| )(?:all|alle|alles|tout|tous|toutes|todo|todos|todas|tutti|tutto|tudo|wszystk\p{L}*|vse|vsechn\p{L}*|alla|kaikki|mindet|osszes\p{L}*|toate|tot|tumunu|hepsini|ολ\p{L}*|все|всі|всички|sve)(?: |$)/u;
    const NEEDED = /necessar|essential|essentiel|essenziel|essencia|esencial|essenzial|notwendig|erforderlich|necesar|noodzakelijk|niezbed|koniecz|nezbytn|nutn|nodvand|nodvend|valttamat|szukseges|gerekli|zorunlu|необход|обязательн|необхідн|απαραιτητ/;
    return zephiumNamedNotice(name) || ALL.test(refusal) || NEEDED.test(refusal) || zephiumCookieWord().test(refusal)
        || /すべて|全て|必須|必要|クッキー|全部|仅必要|모두|필수|쿠키/.test(label);
}
function zephiumFolded(text) {
    return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
        .replace(/[łøđıß]/g, (ch) => ({ 'ł': 'l', 'ø': 'o', 'đ': 'd', 'ı': 'i', 'ß': 'ss' })[ch]).replace(/\s+/g, ' ');
}
function zephiumCookieWord() {
    return /(?:cookie|ciastecz|evaste|cerez|informasjonskapsler|sutik|kolacic|куки|クッキー|쿠키)/;
}
function zephiumNamedNotice(name) {
    return /cookie|consent|gdpr/i.test(name) || zephiumNoticeProduct(name);
}
// Whether a text speaks of cookies as sites do.
function zephiumSpeaksOfCookies(before) {
    const text = zephiumFolded(before), cookies = zephiumCookieWord().source;
    if (!zephiumCookieWord().test(text) && !/クッキー|쿠키/.test(before)) return false;
    // A second word from the world of sites. What a bakery or a parcel could say as well, "personalised", "tracking number" or "our partner", is not among them.
    const use = 'usamos|utiliz|utilis|usiamo|verwend|nutzen|nutzt|gebruik|uzywa|korzysta|wykorzyst|pouziva|anvand|bruker|bruger|kaytta|kaytam|hasznal|folosi|kullan|koristi|χρησιμοποι|использ|використ|използва';
    return [
        /\b(?:your|our|cookie|data) privacy\b|privacy (?:policy|notice|statement|settings|preferences|choices)|privacidad|privacidade|privacybeleid|datenschutz|confidentialite|vie privee|prywatnosc|soukromi|integritetspolicy|personvern|privatlivs|tietosuoja|yksityisyy|adatved|adatkezel|confidentialitat|gizlilik|απορρητ|конфиденциальн|конфіденціин|поверителност|privatnost/,
        /analytic|analysecookies|analyse-cookies|analitic|analitiq|analityk|analytisch|analytick|statistik-?cookies|statistics|statistisch|statistiques|estadistic|estatistic|statistiche|statystycz|istatisti|στατιστικ|аналитик|аналітик|статистик/,
        /advertis|(?:targeted|personali[sz]ed|relevant) ads\b|werbung|werbezweck|publicitair|publicitari|publicidad|publicidade|pubblicit|advertentie|reklam|mainon|mainost|hirdetes|publicitat|διαφημ|реклам/,
        /\bpersonali[sz]\w* (?:content|experience)|browsing experience|trackers?\b|tracking (?:technolog|cookies)|similar technologies|third[- ]party cookies|cookies? (?:policy|notice|settings|preferences)|website traffic|site traffic/,
        /\b(?:our|trusted|selected|advertising|\d+) (?:\w+ )?partners\b|unsere[nr]? (?:\d+ )?partner|nos (?:\d+ )?partenaires|nuestros (?:\d+ )?socios|nostri (?:\d+ )?partner|onze (?:\d+ )?partners|nossos (?:\d+ )?parceiros|nas\w+ (?:\d+ )?partner/,
        /on (?:your|a|this) device|auf (?:ihrem|deinem|einem) gerat|votre (?:appareil|terminal)|(?:tu|su|seu|tuo|suo) dispositivo|(?:uw|je) apparaat|urzadzeni|zarizeni|(?:din|dit|på din) enhe[td]|laitte|eszkoz|dispozitivul|cihazin|συσκευ|устроиств|пристро/,
        /\bwe (?:\w+ )?use (?:(?!in |for )\w+ ){0,3}cookies|\b(?:site|website|page|app|service)s? (?:\w+ )?uses? (?:\w+ ){0,2}cookies/,
        new RegExp(`(?:${use})[^.!?]{0,60}${cookies}|${cookies}[^.!?]{0,60}(?:${use})`),
    ].some((words) => words.test(text)) || /プライバシー|広告|分析|使用し|利用し|隐私|隱私|广告|廣告|使用|개인정보|광고|분석|사용/.test(before);
}
// The products that ask for a site, by the names they give their elements.
function zephiumNoticeProduct(name) {
    return /onetrust|optanon|cybotcookiebot|didomi|usercentrics|qc-cmp2|sp_message_container|sp_choice_type|truste(?!d)|trustarc|cmpbox|cmplz|cky-consent|iubenda-cs|klaro|osano-cm|axeptio|tarteaucitron|borlabs|fc-consent-root|evidon|termly-/i.test(name);
}
