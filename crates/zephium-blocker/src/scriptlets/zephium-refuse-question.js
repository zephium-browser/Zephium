// Zephium's own, for a site no list knows: where a page plainly asks about its cookies and offers a plain refusal beside an acceptance, that refusal is pressed, once. Anything less sure is left to the person: a question with fields to fill in, one that offers to pay instead, one where a refusal is only found behind settings. It never presses an acceptance and never opens settings. Where a list only hid the question, and the page waits for an answer with its scrolling held, the scrolling is given back. Where there is no plain refusal, a notice that only floats over the page is put out of sight and nothing is answered; "only necessary" is a yes to something, and is not pressed. No observer: a few looks while the page settles, then nothing.
function zephiumRefuseQuestion() {
    const SPOTS = '[id*="cookie" i], [class*="cookie" i], [id*="consent" i], [class*="consent" i], [id*="gdpr" i], [class*="gdpr" i], [aria-label*="cookie" i], [role="dialog"], [role="alertdialog"], [aria-modal="true"], dialog[open], [id*="onetrust" i], #didomi-host, #usercentrics-root, #qc-cmp2-container, #cmpbox, [id^="sp_message_container"], #tarteaucitronRoot, .osano-cm-window, #axeptio_overlay';
    const BUTTONS = 'button, [role="button"], input[type="button"], input[type="submit"], a[href^="#"], a[href^="javascript:"], a:not([href])';
    const TOPIC = /cookie|ciastecz|evaste|eväste|çerez|informasjonskapsler|sütik|kolačić|куки|クッキー|쿠키/i;
    // "Pay or accept", and a wall behind which something has to be bought.
    const PAY = /\b(?:subscri|abonn|abonam|pur[- ]abo|premium|suscri|assin|betal|bezahl|payer|pay\b|płat|paga)|[€£$]\s?\d|\d\s?[€£]|ohne werbung|ad[- ]free|sans pub/i;
    // What belongs to a whole page is no notice, whatever it is called.
    const PAGE = 'main, nav, article, [role="main"], [role="navigation"], [role="feed"], [role="grid"]';
    // A notice in a frame of its own: the frame's address says so, or is that of a product that asks for sites. "message" alone is also mail.
    const framed = self !== self.top;
    if (framed && !/(?:^|[^a-z])(?:consent|cookies?|gdpr|cmp(?:v?\d+)?|sourcepoint(?:cmp)?)(?:[^a-z]|$)/i.test(location.hostname + location.pathname)
        && !/(?:^|\.)(?:privacy-mgmt\.com|sp-prod\.net|consensu\.org|trustarc\.com|onetrust\.com|cookiebot\.com|usercentrics\.eu|consentmanager\.net)$/i.test(location.hostname)) return;
    const MOST = framed ? 20000 : 6000;
    const label = (button) => (button.getAttribute('aria-label') || button.value || button.textContent || '').trim();
    const called = (spot) => `${spot.id} ${spot.getAttribute('class') ?? ''} ${spot.getAttribute('aria-label') ?? ''}`;
    const shown = (element) => {
        const box = element.getBoundingClientRect();
        return box.width > 0 && box.height > 0 && element.checkVisibility({ visibilityProperty: true });
    };
    // What is written in `root`, up to `end`, one piece apart from the next; a program or a style beside it is no text.
    const written = (root, end) => {
        const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        let text = '';
        for (let node; text.length <= MOST && (node = walk.nextNode());) {
            if (end && end.compareDocumentPosition(node) & (Node.DOCUMENT_POSITION_FOLLOWING | Node.DOCUMENT_POSITION_CONTAINED_BY)) break;
            if (!/^(?:script|style|noscript|template)$/i.test(node.parentElement?.localName ?? '')) text += ` ${node.data}`;
        }
        return text;
    };
    // What a thing offers, if it can be a notice at all: it has to offer an acceptance, or it is no question.
    const notice = (spot) => {
        const scope = spot.shadowRoot ?? spot;
        const text = written(scope);
        if (text.length > MOST || !TOPIC.test(text) || PAY.test(text)) return null;
        if (!framed && scope.querySelector(PAGE)) return null;
        if (scope.querySelector('input:is([type="text"], [type="email"], [type="password"], [type="search"], [type="tel"], [type="number"], :not([type])), textarea, [contenteditable="true"]')) return null;
        const buttons = [...scope.querySelectorAll(BUTTONS)].slice(0, 60);
        const offers = (wanted) => buttons.filter((button) => zephiumChoice(label(button)) === wanted);
        return offers('accept').length > 0 ? { scope, text, offers } : null;
    };
    const refusal = (spot) => {
        const asks = notice(spot);
        const no = asks?.offers('refuse').filter((button) => !button.disabled && shown(button)) ?? [];
        // Only one way to refuse, or it is not plain.
        if (no.length !== 1) return null;
        // In a frame the product is told by what it calls its buttons.
        return zephiumPlainRefusal(called(framed ? no[0] : spot), label(no[0]), written(asks.scope, no[0])) ? no[0] : null;
    };
    const fixed = (element) => {
        let around = element;
        while (around && !/fixed|sticky/.test(getComputedStyle(around).position)) around = around.parentElement;
        return around === document.body || around === document.documentElement ? null : around;
    };
    // What floats over the page around the answers `wanted`, for where the page calls it by no name we know.
    const choices = new Map();
    const floating = (wanted) => {
        const all = [...document.querySelectorAll(BUTTONS)], found = new Set();
        for (const button of all.length > 800 ? [...all.slice(0, 400), ...all.slice(-400)] : all) {
            const name = label(button);
            if (!choices.has(name)) choices.set(name, zephiumChoice(name));
            const around = choices.get(name) === wanted && fixed(button);
            if (around) found.add(around);
        }
        return [...found];
    };
    const holds = () => [document.documentElement, document.body].filter((one) => /hidden|clip/.test(getComputedStyle(one).overflowY));
    // Nothing is pressed and nothing stored: it is only out of sight, and only where the page can be used without it.
    const putAway = (spot) => {
        const asks = notice(spot);
        if (!asks || asks.offers('refuse').length > 0 || !zephiumSpeaksOfCookies(asks.text)) return;
        if (!zephiumNamedNotice(called(spot)) && asks.offers('needed').length === 0) return;
        const around = fixed(asks.offers('accept').find(shown));
        const thing = around && spot.contains(around) ? spot : around;
        if (!thing || thing !== spot && !notice(thing) || holds().length > 0 || getComputedStyle(document.body).position === 'fixed') return;
        const before = [thing.style.getPropertyValue('display'), thing.style.getPropertyPriority('display')];
        thing.style.setProperty('display', 'none', 'important');
        // An empty sheet of its own may still lie over everything.
        const over = fixed(document.elementFromPoint(innerWidth / 2, innerHeight / 3));
        const box = over?.getBoundingClientRect();
        if (box && box.width * box.height > innerWidth * innerHeight * 0.9 && written(over).trim() === '') thing.style.setProperty('display', ...before);
    };
    let done = false;
    const look = (after) => {
        if (done || !document.body) return;
        const named = framed ? [document.body] : [...document.querySelectorAll(SPOTS)].slice(0, 60)
            .filter((spot) => spot !== document.body && spot !== document.documentElement);
        for (const spot of framed ? named : [...named, ...floating('refuse')]) {
            const button = refusal(spot);
            if (button) { done = true; button.click(); return; }
        }
        // Not at once, for a refusal may still come.
        if (!framed && after >= 900) for (const spot of [...named, ...floating('needed')]) putAway(spot);
    };
    // Held behind a question that is out of sight, with more below and nothing else in front.
    const free = () => {
        const root = document.documentElement, body = document.body;
        if (framed || !body) return;
        const held = holds();
        const still = getComputedStyle(body).position === 'fixed';
        if (held.length === 0 && !still) return;
        // Asked last, for it has the page laid out.
        if (root.scrollHeight <= innerHeight * 1.2 && body.scrollHeight <= innerHeight * 1.2) return;
        const spots = [...document.querySelectorAll(SPOTS)].filter((spot) => spot !== root && spot !== body);
        const gone = spots.filter((spot) => getComputedStyle(spot).display === 'none'
            && (/cookie|consent|gdpr/i.test(called(spot)) || zephiumNoticeProduct(called(spot))));
        if (gone.length === 0 || spots.some((spot) => spot.matches('dialog, [role$="dialog"], [aria-modal="true"]') && shown(spot))) return;
        // Out of sight by our hand, and not because the page put it away: then something else holds the page.
        const sheets = [...document.adoptedStyleSheets].filter((sheet) => !sheet.disabled);
        for (const sheet of sheets) sheet.disabled = true;
        const ours = gone.some((spot) => getComputedStyle(spot).display !== 'none');
        for (const sheet of sheets) sheet.disabled = false;
        if (!ours) return;
        for (const one of held) one.style.setProperty('overflow', one === root ? 'auto' : 'visible', 'important');
        if (still) body.style.setProperty('position', 'static', 'important');
    };
    const start = () => { for (const after of [0, 300, 900, 2000, 4000, 8000]) setTimeout(() => { look(after); free(); }, after); };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
    else start();
}
