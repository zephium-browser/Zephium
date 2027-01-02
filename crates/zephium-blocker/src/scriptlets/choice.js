// What the label of one control in a cookie notice chooses: 'refuse', 'accept', 'needed' for only what the site calls necessary, which is a yes to something, or null for anything else. The words are those of zephium-page-assist's consent.rs, which reads the same labels for the agent.
function zephiumChoice(raw) {
    const fold = (text) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()
        .replace(/[łøđı]/g, (ch) => ({ 'ł': 'l', 'ø': 'o', 'đ': 'd', 'ı': 'i' })[ch])
        .split(/[^\p{L}\p{N}]+/u).filter((word) => word !== '').join(' ');
    if (typeof raw !== 'string' || raw.length > 80) return null;
    const name = fold(raw), words = name.split(' ');
    if (name === '') return null;
    const any = (stems) => words.some((word) => stems.some((stem) => word.startsWith(stem)));
    const whole = ['拒否', 'すべて拒否', 'すべて拒否する', '拒否する', '拒绝', '全部拒绝', '拒绝全部', '拒絕', '全部拒絕', '거부', '모두 거부'];
    if (whole.some((one) => fold(one) === name)) return 'refuse';
    if (['必須のみ', '必要なcookieのみ', '必要なcookieのみ使用', '仅必要', '필수만'].some((one) => fold(one) === name)) return 'needed';
    if (['同意', '許可', '允许', '允許', '接受', '受け入れ', '동의', '수락', '허용'].some((part) => name.includes(fold(part)))) return 'accept';
    const YES = ['accept', 'agree', 'allow', 'akcept', 'zaakcept', 'zgadzam', 'akzeptier', 'zustimm', 'acept', 'accett', 'akkoord', 'aanvaard', 'aceit', 'souhlas', 'godkann', 'tillat', 'tillad', 'erlaub', 'autorisi', 'permit', 'consentir', 'einwillig', 'hyvaksy', 'salli', 'elfogad', 'kabul', 'izin', 'αποδοχ', 'αποδεχ', 'приня', 'прииня', 'соглас', 'погодж', 'prihvat', 'sprejm', 'godta'];
    const NO = ['reject', 'declin', 'refus', 'deny', 'odrzuc', 'ablehn', 'rechaz', 'rifiut', 'weiger', 'recus', 'odmitn', 'avvis', 'neka', 'afvis', 'hylkaa', 'elutasit', 'resping', 'reddet', 'απορριψ', 'отклон', 'відхил', 'odbij', 'zavrn'];
    const ONLY = {
        only: 'necessar essential', tylko: 'niezbed koniecz', nur: 'notwendig erforderlich essenziel', uniquement: 'necessair essentiel',
        seulement: 'necessair essentiel', solo: 'necesari esencial necessari essenzial', alleen: 'noodzakelijk essentieel',
        apenas: 'necessari essencia', somente: 'necessari essencia', pouze: 'nezbytn nutn', jen: 'nezbytn nutn', endast: 'nodvand essentiel',
        bara: 'nodvand essentiel', kun: 'nodvend', bare: 'nodvend', vain: 'valttamat', csak: 'szukseges', doar: 'necesar esential',
        numai: 'necesar esential', yalnizca: 'gerekli zorunlu', sadece: 'gerekli zorunlu', 'только': 'необходим обязательн', 'лише': 'необхідн обов', 'μονο': 'απαραιτητ',
    };
    const SMALL = ['use', 'strictly', 'the', 'cookies', 'cookie', 'pliki', 'technisch', 'les', 'des', 'los', 'las', 'i', 'os', 'de', 'kakor'];
    const WITHOUT = ['without', 'ohne', 'sans', 'sin', 'senza', 'zonder', 'sem', 'bez', 'utan', 'uden', 'uten', 'ilman', 'fara', 'без'];
    const both = words.some((word) => ['and', 'und', 'et', 'y', 'e', 'i', 'en', 'og', 'och'].includes(word));
    // "Continue without accepting": the word for it follows, at most one other between them.
    if (!both && words.some((word, at) => WITHOUT.includes(word) && words.slice(at + 1, at + 3).some((next) => YES.some((stem) => next.startsWith(stem))))) return 'refuse';
    const negated = words.some((word, at) => !(word === 'non' && /^(?:essen|neces|notwend)/.test(words[at + 1] ?? '')) && ['not', 'non', 'nicht', 'nie', 'pas', 'no', 'nao', 'niet', 'inte', 'dont'].includes(word));
    if (['do not accept', 'do not agree', 'do not consent', 'disagree', 'nicht akzeptieren', 'nicht zustimmen', 'ne pas accepter', 'no aceptar', 'non accettare', 'nie zgadzam sie', 'nie akceptuje'].includes(name.replace(/^(?:no )?i /, ''))) return 'refuse';
    for (const only of words) {
        const needed = Object.hasOwn(ONLY, only) ? ONLY[only].split(' ') : [];
        if (!negated && needed.length > 0 && any(needed)
            && words.every((word) => word === only || SMALL.includes(word) || needed.some((stem) => word.startsWith(stem)) || YES.some((stem) => word.startsWith(stem)))) return 'needed';
    }
    if (any(YES) || (negated && any(NO)) || ['yes', 'tak', 'ja', 'oui', 'si', 'sim', 'ano', 'consent', 'i consent'].includes(name)) return 'accept';
    return !negated && any(NO) ? 'refuse' : null;
}
