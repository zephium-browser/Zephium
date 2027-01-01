// Implements set-cookie-reload from uBlock Origin's wiki, Resources Library: set-cookie, and the page once more when the cookie was not there.
function zephiumSetCookieReload(name, raw, path = '', ...pairs) {
    zephiumSetCookie(name, raw, path, ...pairs, 'reload', '1');
}
