// Implements set-attr from uBlock Origin's wiki, Resources Library: an attribute of the named elements gets a small number, a yes, a no, nothing, or, in brackets, what another of its attributes says. Nothing that runs can be set.
function zephiumSetAttr(selector, name, raw = '', when = '') {
    if (!selector || !/^[A-Za-z][\w-]*$/.test(name ?? '') || /^(?:on|style$|srcdoc$|href$|action$|formaction$)/i.test(name)) return;
    const copied = /^\[([\w-]+)\]$/.exec(raw)?.[1];
    const fixed = ['', 'true', 'false'].includes(raw) || (/^\d{1,5}$/.test(raw) && Number(raw) <= 32767);
    if (!copied && !fixed) return;
    zephiumWhenThere(() => {
        for (const element of document.querySelectorAll(selector)) {
            const value = copied ? element.getAttribute(copied) : raw;
            if (/^src$/i.test(name) && !(element.localName === 'img' && /^https?:/i.test(value ?? ''))) continue;
            if (value !== null && element.getAttribute(name) !== value) element.setAttribute(name, value);
        }
    }, when);
}
