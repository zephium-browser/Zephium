// Which buttons the lab may press, without opening a browser.
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = require('node:fs').readFileSync(require.resolve('./reject.js'), 'utf8');

function press(text, {notice = true, href = null, frame = false, host = 'news.example'} = {}) {
  let pressed = 0, tick;
  const node = (extra) => ({
    id: '', className: '', tagName: 'DIV', textContent: '', parentElement: null,
    getAttribute: () => null, getRootNode: () => ({}), ...extra,
  });
  const body = node({tagName: 'BODY', textContent: 'We use cookies ' + text});
  const box = node({id: notice ? 'cookie-banner' : 'menu', textContent: notice ? 'We use cookies' : 'Menu',
    parentElement: body});
  const button = node({tagName: href === null ? 'BUTTON' : 'A', innerText: text, parentElement: box,
    getAttribute: () => href, click: () => pressed++,
    getBoundingClientRect: () => ({width: 90, height: 30})});
  const page = {
    location: new URL(`https://${host}/`),
    document: {body, documentElement: node({}), querySelectorAll: s => s === '*' ? [] : [button]},
    getComputedStyle: () => ({visibility: 'visible', position: 'static'}),
    setInterval: fn => { tick = fn; return 1; }, clearInterval() {},
  };
  page.window = page;
  page.top = frame ? {} : page;
  vm.runInNewContext(source, page);
  tick();
  return pressed;
}

for (const text of ['Reject all', '  Alle ablehnen ', 'Odrzuć wszystkie', 'Tout refuser',
  'Rechazar todo', 'I do not agree', 'Continuer sans accepter →',
  'I Reject All (except Strictly Necessary)', 'ESSENTIAL COOKIES ONLY', 'Continue without agreeing',
  'Do Not Consent', 'Reject Non-Essential']) {
  assert.equal(press(text), 1, text);
}
for (const text of ['Accept all', 'Agree', 'Reject all and subscribe', 'Accept only essential cookies',
  'Manage options', 'Save choices', 'OK', 'Zgadzam się', 'Akzeptieren', 'J’accepte']) {
  assert.equal(press(text), 0, text);
}
assert.equal(press('Decline', {notice: false}), 0);
assert.equal(press('Odrzuć wszystko', {notice: false, host: 'consent.google.com'}), 1);
assert.equal(press('Zaakceptuj wszystko', {notice: false, host: 'consent.google.com'}), 0);
assert.equal(press('Reject all', {href: '/subscribe'}), 0);
assert.equal(press('Reject all', {href: '#'}), 1);
