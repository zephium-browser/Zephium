// Synthetic event, resource and DOM observations. Never contact a site.
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = require('node:fs').readFileSync(require.resolve('./trace.js'), 'utf8')
  .replace('/*hosts*/', '[["tracker.test",8001]]');

function probe(host) {
  const events = {};
  class Target { addEventListener(type, fn) { this[type] = fn; } }
  const page = {
    addEventListener(type, fn) { (events[type] ??= []).push(fn); },
    document: {}, location: new URL('https://' + host + '/watch'),
    performance: {now: () => 10}, URL, EventTarget: Target,
    HTMLScriptElement: class extends Target {}, HTMLImageElement: class extends Target {},
    Response: class { json() { return Promise.resolve({}); } }, NodeFilter: {SHOW_ELEMENT: 1, SHOW_TEXT: 4},
    PerformanceObserver: class {
      constructor(fn) { events.resource = entries => fn({getEntries: () => entries}); }
      observe() {}
      disconnect() {}
    },
    setTimeout() {}, setInterval(fn) { events.tick = fn; }, clearInterval() {},
  };
  page.window = page.top = page;
  vm.runInNewContext(source, page);
  return {page, events, read: () => JSON.parse(JSON.stringify(page.__labTrace(true)))};
}

assert.equal(probe('www.foxnews.com.example').page.__labTrace, undefined);
{
  const {page, events, read} = probe('www.foxnews.com');
  const target = new page.HTMLScriptElement();
  target.src = 'https://a.tracker.test/private';
  page.document.currentScript = {firstChild: {length: 10, data: '__apNoHold'}};
  target.addEventListener('error', function() { clearTimeout(1); });
  assert.equal(typeof target.error, 'function');
  for (const fn of events.error) fn({target, isTrusted: true});
  const current = vm.runInContext('window', page);
  for (const fn of events.error) fn({target: current, isTrusted: true, filename: 'https://www.foxnews.com/private',
    message: "Can't find variable: Taplytics private", error: {name: 'ReferenceError'}, lineno: 1, colno: 2});
  const rows = read();
  assert.deepEqual(rows.find(r => r[0] === 'listener'), ['listener',10,8001,2,2,101]);
  assert.deepEqual(rows.find(r => r[0] === 'error'), ['error',10,19,1,8,8]);
  assert.deepEqual(rows.find(r => r[0] === 'failed'), ['failed',10,8001,1,64,0]);
  assert(!JSON.stringify(rows).includes('private'));
}
{
  const {page, events, read} = probe('www.youtube.com');
  page.ytcfg = {get: () => ({client: {userAgent: 'Mozilla/5.0 (private; oaeb)'}})};
  const video = {readyState: 0, buffered: {length: 0}};
  const player = {
    querySelector: () => video, classList: {contains: () => false},
    getStatsForNerds: () => ({buffer_health_seconds: '0.00 s', resolution: '0x0'}),
    getPlayerState: () => 3, addEventListener(_, fn) { this.signal = fn; },
    loadVideoById(id) { assert.equal(this, player); return id; },
  };
  page.document.getElementById = () => player;
  events.tick();
  player.signal();
  assert.equal(player.loadVideoById('private'), 'private');
  events.resource([{name: 'https://www.youtube.com/youtubei/v1/player?private',
    startTime: 3, responseEnd: 8, initiatorType: 'fetch'}]);
  const rows = read();
  assert.deepEqual(rows.find(r => r[0] === 'player'), ['player',10,2,5,199,0]);
  assert.deepEqual(rows.slice(-3), [['snackbar',10],['reload',10],['request',10,1,3,8,1]]);
  assert(!JSON.stringify(rows).includes('private'));
}
{
  const {page, read} = probe('www.msn.com');
  const shadowRoot = {};
  const tile = {matches: s => s.includes('.me-stripe-tile-content'), getBoundingClientRect: () => ({width: 80, height: 72})};
  page.scrollY = 0;
  page.document.createTreeWalker = root => {
    const nodes = root === shadowRoot ? [tile] : [{shadowRoot, matches: () => false}];
    return {nextNode: () => nodes.shift()};
  };
  const rows = read();
  assert.deepEqual(rows.find(r => r[0] === 'match'), ['match',10,8193,1,80,72]);
  assert.deepEqual(rows.at(-1), ['layout',10,0,1,0,0]);
}
{
  const {page, read} = probe('www.lemonde.fr');
  page.scrollY = 1620;
  const parentElement = {
    localName: 'div', getAttribute: () => 'private', getRootNode: () => page.document,
    getBoundingClientRect: () => ({height: 56}), matches: () => false,
    querySelector: s => s === '.dfp__container' ? {} : null,
  };
  const nodes = [{nodeType: 3, length: 30, data: 'La suite après cette publicité', parentElement}];
  page.document.createTreeWalker = () => ({nextNode: () => nodes.shift()});
  const rows = read();
  assert.deepEqual(rows.find(r => r[0] === 'label'), ['label',10,0,0,256,56]);
  assert(!JSON.stringify(rows).includes('private'));
}
{
  const {events, read} = probe('www.foxnews.com');
  events.resource(['one?token=private','one#fragment','two'].map(path => ({
    name: 'https://a.tracker.test/' + path, initiatorType: 'script'
  })));
  const rows = read().filter(r => r[0] === 'timing');
  assert.equal(rows.length, 3);
  assert.deepEqual(rows[0], rows[1]);
  assert.notDeepEqual(rows[0], rows[2]);
  assert.deepEqual(rows[0].slice(4), [1,8001]);
  assert(!JSON.stringify(rows).includes('private'));
}
