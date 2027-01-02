// Implements trusted-set-cookie-reload from uBlock Origin's wiki, Resources Library.
function zephiumTrustedSetCookieReload(name, raw = '', age = '', path = '', ...pairs) {
    zephiumTrustedSetCookie(name, raw, age, path, ...pairs, 'reload', '1');
}
