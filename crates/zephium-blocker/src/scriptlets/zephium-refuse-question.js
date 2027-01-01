// Zephium's own, for a site no list knows: where a page plainly asks about its cookies and offers a plain refusal beside an acceptance, that refusal is pressed, once. Anything less sure is left to the person: a question with fields to fill in, one that offers to pay instead, one where a refusal is only found behind settings. It never presses an acceptance and never opens settings. Where a list only hid the question, and the page waits for an answer with its scrolling held, the scrolling is given back. No observer: a few looks while the page settles, then nothing.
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
    const MOST = 6000;
    const label = (button) => (button.getAttribute('aria-label') || button.value || button.textContent || '').trim();
    const called = (spot) => `${spot.id} ${spot.getAttribute('class') ?? ''} ${spot.getAttribute('aria-label') ?? ''}`;
    const shown = (element) => {
        const box = element.getBoundingClientRect();
        return box.width > 0 && box.height > 0 && element.checkVisibility({ visibilityProperty: true });
    };
    const refusal = (spot) => {
        const scope = spot.shadowRoot ?? spot;
        const text = (scope.textContent ?? '').slice(0, MOST + 1);
        if (text.length > MOST || !TOPIC.test(text) || PAY.test(text)) return null;
        if (!framed && scope.querySelector(PAGE)) return null;
        if (scope.querySelector('input:is([type="text"], [type="email"], [type="password"], [type="search"], [type="tel"], [type="number"], :not([type])), textarea, [contenteditable="true"]')) return null;
        const buttons = [...scope.querySelectorAll(BUTTONS)].slice(0, 60);
        const chosen = buttons.map((button) => [zephiumChoice(label(button)), button]);
        const no = chosen.filter(([choice, button]) => choice === 'refuse' && !button.disabled && shown(button));
        // Beside an acceptance, or it is no question; and only one way to refuse, or it is not plain.
        if (no.length !== 1 || !chosen.some(([choice]) => choice === 'accept')) return null;
        const button = no[0][1];
        const before = document.createRange();
        before.setStart(scope, 0);
        before.setEndBefore(button);
        return zephiumPlainRefusal(framed ? '' : called(spot), label(button), before.toString()) ? button : null;
    };
    let done = false;
    const look = () => {
        if (done || !document.body) return;
        const spots = framed ? [document.body] : [...document.querySelectorAll(SPOTS)].slice(0, 60);
        for (const spot of spots) {
            if (spot === document.body && !framed || spot === document.documentElement) continue;
            const button = refusal(spot);
            if (button) { done = true; button.click(); return; }
        }
    };
    // Held behind a question that is out of sight, with more below and nothing else in front.
    const free = () => {
        const root = document.documentElement, body = document.body;
        if (framed || !body) return;
        const held = [root, body].filter((one) => /hidden|clip/.test(getComputedStyle(one).overflowY));
        const fixed = getComputedStyle(body).position === 'fixed';
        if (held.length === 0 && !fixed) return;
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
        if (fixed) body.style.setProperty('position', 'static', 'important');
    };
    const start = () => { for (const after of [0, 300, 900, 2000, 4000, 8000]) setTimeout(() => { look(); free(); }, after); };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
    else start();
}
