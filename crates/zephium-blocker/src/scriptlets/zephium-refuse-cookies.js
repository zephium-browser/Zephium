// Zephium's own scriptlet, run only from Zephium's built-in rules: where a site asks everybody about its cookies, the site's own refusal is pressed, and the question stays out of sight until it is gone. A page may not listen yet when it is pressed first, so it is pressed again after a while. A question that stays is shown, and the person decides. The refusal is all that is ever pressed: nothing is accepted and no settings are opened.
function zephiumRefuseCookies(question, refusal) {
    if (!question || !refusal || self !== self.top) return;
    const unseen = new CSSStyleSheet();
    unseen.replaceSync(`:is(${question}) { opacity: 0 !important; pointer-events: none !important; }`);
    // Until the next try, and the last one until it is shown. One that sends a form waits for the page that follows.
    const PAUSES = [400, 800, 1600, 3200], SENT = 4000;
    // How long after it has loaded a page may still come to ask.
    const LATE = 3000;
    let next = 0, timer;
    const asked = () => document.querySelector(question)?.checkVisibility() === true;
    const end = () => {
        clearTimeout(timer);
        observer.disconnect();
        self.removeEventListener('load', loaded);
        document.adoptedStyleSheets = document.adoptedStyleSheets.filter((sheet) => sheet !== unseen);
    };
    const press = () => {
        timer = undefined;
        const button = asked() && next < PAUSES.length ? document.querySelector(refusal) : null;
        if (!button) return end();
        const sends = button.form?.hasAttribute('action');
        timer = setTimeout(press, sends ? SENT : PAUSES[next]);
        next += sends ? 2 : 1;
        button.click();
    };
    const look = () => {
        if (next === 0) {
            if (document.querySelector(refusal) && asked()) press();
        } else if (!asked()) end();
    };
    const loaded = () => setTimeout(() => next === 0 && end(), LATE);
    const observer = new MutationObserver(look);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, unseen];
    observer.observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class', 'hidden'] });
    self.addEventListener('load', loaded, { once: true });
}
