// Implements remove-cookie from uBlock Origin's wiki, Resources Library: takes this site's cookies with that name away, now and when the page is left.
function zephiumRemoveCookie(raw = '') {
    const wanted = raw === '' ? null : zephiumGuard(raw);
    if (!wanted) return;
    const remove = () => {
        for (const pair of document.cookie.split(/;\s*/)) {
            const name = pair.split('=')[0];
            if (name === '' || !wanted(name)) continue;
            const labels = location.hostname.split('.');
            const gone = `${name}=; path=/; expires=Thu, 01 Jan 1970 00:00:00 GMT`;
            document.cookie = gone;
            for (let i = 0; i < labels.length - 1; i++) document.cookie = `${gone}; domain=${labels.slice(i).join('.')}`;
        }
    };
    remove();
    self.addEventListener('pagehide', remove);
}
