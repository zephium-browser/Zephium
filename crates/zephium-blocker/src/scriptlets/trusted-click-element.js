// Implements trusted-click-element from uBlock Origin's wiki, Resources Library: presses the named elements in their order, each once it is there. `>>>` goes into an open shadow root, "cookie:" and "localStorage:" name what has to be there (or, with "!", must not be), and the delay is waited before the first press. It gives up ten seconds after the page has loaded.
function zephiumTrustedClickElement(selectors, when = '', delay = '') {
    if (typeof selectors !== 'string' || selectors === '') return;
    const steps = zephiumSelectors(selectors);
    for (const wanted of /^(?:|'')$/.test(when.trim()) ? [] : when.split(',')) {
        const match = /^\s*(!?)(cookie|localStorage):([^=]+?)(?:=.*)?\s*$/.exec(wanted);
        if (!match) return;
        let there = false;
        try {
            there = match[2] === 'cookie'
                ? document.cookie.split(/;\s*/).some((pair) => pair.split('=')[0].includes(match[3]))
                : Object.keys(localStorage).some((key) => key.includes(match[3]));
        } catch {}
        if (there === (match[1] === '!')) return;
    }
    const REFUSES = /reject|declin|refus|deny|disagree|necessar|essential|required|without/i;
    const find = (step) => {
        let scope = document, found = null;
        for (const part of step.split('>>>')) {
            if (!scope) return null;
            try { found = scope.querySelector(part.trim()); } catch { return null; }
            scope = found?.shadowRoot;
        }
        return found;
    };
    let timer, last;
    const end = () => { clearTimeout(timer); clearTimeout(last); observer.disconnect(); };
    const press = () => {
        timer = undefined;
        while (steps.length > 0) {
            const element = find(steps[0]);
            if (!element) return;
            const step = steps.shift();
            // Only what refuses is pressed: it says so itself, or the rule calls it that and it does not say yes.
            const choice = zephiumChoice((element.getAttribute('aria-label') || element.value || element.textContent || '').trim());
            if (choice !== 'refuse' && (choice === 'accept' || !REFUSES.test(step))) return end();
            element.click();
        }
        end();
    };
    // Changes come in bursts; one look after each is enough.
    const look = () => { timer ??= setTimeout(press, 50); };
    const observer = new MutationObserver(look);
    setTimeout(() => {
        observer.observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class', 'hidden', 'disabled'] });
        look();
    }, Math.min(Number(delay) || 0, 10000));
    const loaded = () => { last = setTimeout(end, 10000); };
    if (document.readyState === 'complete') loaded();
    else self.addEventListener('load', loaded, { once: true });
}
// Selectors separated by commas, but not by those inside brackets or quotes.
function zephiumSelectors(text) {
    const all = [''];
    let depth = 0, quote = '';
    for (let i = 0; i < text.length; i++) {
        const ch = text[i];
        if (ch === '\\') { all[all.length - 1] += ch + (text[++i] ?? ''); continue; }
        if (quote) { if (ch === quote) quote = ''; }
        else if (ch === '"' || ch === "'") quote = ch;
        else if (ch === '(' || ch === '[') depth++;
        else if (ch === ')' || ch === ']') depth--;
        else if (ch === ',' && depth === 0) { all.push(''); continue; }
        all[all.length - 1] += ch;
    }
    return all.map((one) => one.trim()).filter((one) => one !== '');
}
