// Implements set-cookie from uBlock Origin's wiki, Resources Library: a cookie of a fixed set of words or a small number, for the whole site or the named path, and after them "reload, 1" or "domain, site".
function zephiumSetCookie(name, raw, path = '', ...pairs) {
    const value = zephiumAnswer(raw, false);
    if (value === null) return;
    const at = (word) => { const index = pairs.indexOf(word); return index < 0 ? '' : pairs[index + 1] ?? ''; };
    zephiumStoreCookie(name, value, { path: path === 'none' ? '' : path, domain: at('domain'), encode: true, reload: at('reload') !== '' });
}
