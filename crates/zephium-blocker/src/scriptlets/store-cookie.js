// Shared by the cookie scriptlets: writes one cookie for this site, unless it already says so. With `reload`, the page is fetched once more when that changed it, and never a second time for the same answer.
function zephiumStoreCookie(name, value, { age = '', path = '', domain = '', encode = false, reload = false } = {}) {
    if (typeof name !== 'string' || name === '' || /[\s;=,]/.test(name) || /[;\r\n]/.test(value)) return;
    const text = encode ? encodeURIComponent(value) : value;
    const read = () => document.cookie.split(/;\s*/).some((pair) => pair === `${name}=${text}`);
    if (read()) return;
    const parts = [`${name}=${text}`, `path=${path === '' ? '/' : path}`];
    const days = { '1day': 1, '1week': 7, '1month': 30, '1year': 365 }[age];
    const seconds = days ? days * 86400 : Number(age);
    if (age !== '' && Number.isFinite(seconds)) parts.push(`max-age=${Math.trunc(seconds)}`);
    if (domain !== '') parts.push(`domain=${domain}`);
    if (location.protocol === 'https:') parts.push('secure');
    if (/[;\r\n]/.test(path + domain)) return;
    document.cookie = parts.join('; ');
    if (reload && read()) location.reload();
}
