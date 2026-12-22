// Exercise attribution without opening a browser or sending a request.
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = require('node:fs').readFileSync(require.resolve('./observe.js'), 'utf8');

function probe(host, resources = []) {
  const events = {};
  const page = {
    document: {
      documentElement: {scrollWidth: 1280, scrollHeight: 900}, images: [],
      querySelector: () => null, querySelectorAll: () => [],
    },
    performance: {
      getEntriesByType: type => type === 'resource' ? resources : [{loadEventEnd: 400}],
      getEntriesByName: () => [], now: () => 1000, setResourceTimingBufferSize() {},
    },
    addEventListener: (key, fn) => events[key] = fn,
    console: {error() {}}, location: new URL('https://' + host + '/watch'),
    innerWidth: 1280, innerHeight: 900, scrollY: 0, URL, HTMLScriptElement: class {}, HTMLImageElement: class {},
    setTimeout() {}, setInterval(fn) { events.tick = fn; },
  };
  page.top = page.window = page;
  vm.runInNewContext(source, page);
  return {page, events, read: () => page.__measurePage(true)};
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

{
  const {page, read} = probe('www.youtube.com');
  let shown = 0;
  page.document.querySelectorAll = s => s.startsWith('ytd-enforcement')
    ? [{getClientRects: () => ({length: shown})}] : [];
  assert.equal(read().wall, 0);
  shown = 1;
  assert.equal(read().wall, 1);
}
