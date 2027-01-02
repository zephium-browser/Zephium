// Implements trusted-set-cookie from uBlock Origin's wiki, Resources Library: any value, how long it holds, its path, and after them pairs such as "domain, site" and "reload, 1".
function zephiumTrustedSetCookie(name, raw = '', age = '', path = '', ...pairs) {
    const at = (word) => { const index = pairs.indexOf(word); return index < 0 ? '' : pairs[index + 1] ?? ''; };
    const reload = at('reload') !== '';
    zephiumStoreCookie(name, zephiumAnswerTime(raw), { age, path, domain: at('domain'), reload });
}
