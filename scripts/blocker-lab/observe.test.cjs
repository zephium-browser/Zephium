// Exercise refusal and attribution without opening a browser or sending a request.
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = require('node:fs').readFileSync(require.resolve('./observe.js'), 'utf8');

function probe(host, resources = [], buttons = []) {
  const events = {};
  const page = {
    document: {
      documentElement: {scrollWidth: 1280, scrollHeight: 900}, images: [],
      querySelector: () => null, querySelectorAll: s => s === 'form button' ? buttons : [],
    },
    performance: {
      getEntriesByType: type => type === 'resource' ? resources : [{loadEventEnd: 400}],
      getEntriesByName: () => [], now: () => 1000, setResourceTimingBufferSize() {},
    },
    addEventListener: (key, fn) => events[key] = fn,
    console: {error() {}}, location: new URL('https://' + host + '/watch'),
    innerWidth: 1280, innerHeight: 900, URL, HTMLScriptElement: class {}, HTMLImageElement: class {},
    setTimeout() {}, setInterval(fn) { events.tick = fn; },
  };
  page.top = page.window = page;
  vm.runInNewContext(source, page);
  return {page, events, read: () => page.__measurePage(true)};
}

for (const host of ['consent.google.com', 'consent.youtube.com', 'consent.google.com.example', 'www.youtube.com']) {
  const clicks = [];
  const button = (text, action) => ({
    form: {action: 'https://' + action}, hasAttribute: () => false,
    textContent: text, click: () => clicks.push([text, action]),
  });
  const {events} = probe(host, [], [
    button('Accept all', host + '/save'), button('Reject all', 'wrong.example/save'),
    button('Reject all', host + '/another'), button('Reject all', host + '/save'),
  ]);
  events.DOMContentLoaded?.();
  const allowed = host === 'consent.google.com' || host === 'consent.youtube.com';
  assert.deepEqual(clicks, allowed ? [['Reject all', host + '/save']] : []);
}

{
  const url = 'https://ad.doubleclick.net/a';
  const {page, events, read} = probe('www.bbc.com', [
    {responseEnd: 300, name: url, responseStatus: 403, transferSize: 100},
    {responseEnd: 300, name: url, transferSize: 0},
    {responseEnd: 300, name: 'https://notdoubleclick.net/a', transferSize: 100},
  ]);
  assert.equal(read().ads, 0);
  assert.equal(read().unknownAds, 1);
  const target = new page.HTMLScriptElement();
  target.src = url;
  events.load({target, isTrusted: false});
  assert.equal(read().ads, 0);
  events.load({target, isTrusted: true});
  assert.equal(read().ads, 1);
  assert.equal(read().unknownAds, 0);
}

{
  const {page, events, read} = probe('www.youtube.com');
  let frame, ad;
  const video = {requestVideoFrameCallback: f => frame = f, duration: 900, currentTime: 0};
  page.document.querySelector = () => ({querySelector: () => video, classList: {contains: () => ad}});
  for (let i = 1; i <= 5; i++) {
    ad = i !== 3 && i !== 5;
    video.currentTime = i * 2;
    events.tick();
    frame(i * 200, {mediaTime: video.currentTime});
  }
  const row = read();
  assert.equal(row.pre, 1);
  assert.equal(row.mid, 1);
  assert.equal(row.motion, 200);
  assert.equal(row.content, 600);
}
