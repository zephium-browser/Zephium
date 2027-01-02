// Runs the scriptlet library in a sandbox with stand-ins for the page APIs it
// wraps, on synthetic YouTube-shaped payloads.
import { readFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import vm from 'node:vm';

const library = new URL('../../crates/zephium-blocker/src/scriptlets/', import.meta.url);
const source = (name) => readFileSync(new URL(name, library), 'utf8')
  .split('\n').filter((line) => !line.startsWith('//')).join('\n');
const files = [
  'guard.js',
  'callback.js',
  'prevent-timer.js',
  'node-text.js',
  'abort-property.js',
  'prevent-listener.js',
  'prevent-timeout.js',
  'prevent-interval.js',
  'prevent-open.js',
  'prevent-fetch.js',
  'remove-node-text.js',
  'replace-node-text.js',
  'abort-read.js',
  'abort-write.js',
  'abort-script.js',
  'pattern.js', 'constant.js', 'set-constant.js', 'json-pruner.js', 'request-matcher.js', 'timer-booster.js', 'text-replacer.js',
  'json-prune.js', 'json-prune-fetch-response.js', 'json-prune-xhr-response.js', 'nano-settimeout-booster.js',
  'nano-setinterval-booster.js', 'trusted-replace-fetch-response.js', 'trusted-replace-xhr-response.js',
  'trusted-prevent-dom-bypass.js', 'no-xhr-if.js', 'object-editor.js', 'trusted-edit-inbound-object.js',
  'zephium-player-marker.js', 'zephium-refuse-cookies.js'];

const page = (fetchBody) => {
  class FakeXhr extends EventTarget {
    open(method, url) { this.method = method; this.url = url; }
    send() {}
    abort() {}
  }
  for (const name of ['responseText', 'response']) {
    Object.defineProperty(FakeXhr.prototype, name, {
      configurable: true,
      enumerable: true,
      get() {
        const textual = this.responseType === undefined || this.responseType === '' || this.responseType === 'text';
        if (name === 'responseText' && !textual) {
          throw new DOMException('not text', 'InvalidStateError');
        }
        return name === 'response' && this.responseType === 'json' ? JSON.parse(this.body) : this.body;
      },
    });
  }
  // Each page wraps its own Response, as each document does.
  const PageResponse = class Response extends globalThis.Response {};
  const timers = [];
  const context = {
    Response: PageResponse, Request, Headers, XMLHttpRequest: FakeXhr, Event, DOMException, URL, TextEncoder, Blob, console, timers,
    setTimeout: (handler, delay) => timers.push(['timeout', delay]),
    setInterval: (handler, delay) => timers.push(['interval', delay]),
  };
  context.window = context;
  context.self = context;
  context.fetch = async (resource) => {
    const response = new PageResponse(fetchBody, { status: 200, headers: { 'content-type': 'application/json' } });
    Object.defineProperty(response, 'url', { value: String(resource) });
    return response;
  };
  vm.createContext(context);
  vm.runInContext(files.map(source).join('\n'), context);
  return context;
};

const player = () => ({
  playabilityStatus: { status: 'OK' },
  adPlacements: [{ adPlacementRenderer: { config: { kind: 'AD_PLACEMENT_KIND_START' } } }],
  adSlots: [{ adSlotRenderer: {} }],
  playerAds: [{ playerLegacyDesktopWatchAdsRenderer: {} }],
  streamingData: { formats: [1, 2] },
});

// The pruner: chains, wildcards, removal tokens and required props.
{
  const context = page('{}');
  const prune = (remove, require, value) => context.zephiumJsonPruner(remove, require)(value);
  assert.deepEqual(prune('a.b', '', { a: { b: 1, c: 2 } }).value, { a: { c: 2 } });
  assert.deepEqual(prune('[].ad', '', [{ ad: 1, x: 1 }, { ad: 2 }]).value, [{ x: 1 }, {}]);
  assert.deepEqual(prune('*.ad', '', { one: { ad: 1 }, two: { ad: 2, y: 3 } }).value, { one: {}, two: { y: 3 } });
  assert.deepEqual(
    prune('entries.[-].command.isAd', '', { entries: [{ command: { isAd: true } }, { id: 2 }, { command: { isAd: 1 } }] }).value,
    { entries: [{ id: 2 }] },
  );
  assert.deepEqual(prune('slots.{-}.promoted', '', { slots: { a: { promoted: 1 }, b: {} } }).value, { slots: { b: {} } });
  const kept = prune('adPlacements', 'playabilityStatus missing', player());
  assert.equal(kept.changed, false);
  assert.ok(kept.value.adPlacements);
  assert.equal(prune('nothing.here', '', player()).changed, false);
}

// The pattern argument.
{
  const context = page('{}');
  assert.ok(context.zephiumPattern('/\\/player(\\?|$)/')('https://www.youtube.com/youtubei/v1/player?key=1'));
  assert.ok(!context.zephiumPattern('/\\/player(\\?|$)/')('https://www.youtube.com/youtubei/v1/player_ads'));
  assert.ok(context.zephiumPattern('player')('/v1/player'));
  assert.ok(context.zephiumPattern('')('anything'));
  assert.ok(!context.zephiumPattern('/(/')('anything'));
}

{
  const context = page('{}');
  context.zephiumSetConstant('lowerBound', '-32767');
  assert.equal(context.lowerBound, -32767);
  context.zephiumSetConstant('outOfRange', '-32768');
  assert.equal(context.outOfRange, undefined);
}

// json-prune: JSON.parse and Response.json.
{
  const context = page('{}');
  context.zephiumJsonPrune('adPlacements adSlots playerAds');
  const parsed = vm.runInContext(`JSON.parse(${JSON.stringify(JSON.stringify(player()))})`, context);
  assert.deepEqual(Object.keys(parsed), ['playabilityStatus', 'streamingData']);
  const viaResponse = await vm.runInContext(`new Response(${JSON.stringify(JSON.stringify(player()))}).json()`, context);
  assert.deepEqual(Object.keys(viaResponse), ['playabilityStatus', 'streamingData']);
  assert.match(vm.runInContext('String(JSON.parse)', context), /native code/);
}

// json-prune-fetch-response: only matching requests, and the response keeps its address.
{
  const context = page(JSON.stringify(player()));
  context.zephiumJsonPruneFetchResponse('adPlacements adSlots playerAds', '', 'propsToMatch', '/\\/player(\\?|$)/');
  const edited = await context.fetch('https://www.youtube.com/youtubei/v1/player?prettyPrint=false', { method: 'POST' });
  assert.equal(edited.url, 'https://www.youtube.com/youtubei/v1/player?prettyPrint=false');
  assert.equal(edited.status, 200);
  assert.deepEqual(Object.keys(await edited.json()), ['playabilityStatus', 'streamingData']);
  const other = await context.fetch('https://www.youtube.com/youtubei/v1/next');
  assert.ok((await other.json()).adPlacements);
  const named = page(JSON.stringify(player()));
  named.zephiumJsonPruneFetchResponse('adSlots', '', 'propsToMatch', 'method:POST');
  assert.ok((await (await named.fetch('/x', { method: 'GET' })).json()).adSlots);
  assert.equal((await (await named.fetch('/x', { method: 'POST' })).json()).adSlots, undefined);
  const text = page('not json');
  text.zephiumJsonPruneFetchResponse('adSlots', '', 'propsToMatch', 'player');
  assert.equal(await (await text.fetch('/player')).text(), 'not json');
  const plain = page(JSON.stringify(player()));
  plain.zephiumJsonPruneFetchResponse('adSlots', '', 'propsToMatch', 'method:GET');
  assert.equal((await (await plain.fetch('/x')).json()).adSlots, undefined);
  const lower = page(JSON.stringify(player()));
  lower.zephiumJsonPruneFetchResponse('adSlots', '', 'propsToMatch', 'method:POST');
  assert.equal((await (await lower.fetch('/x', { method: 'post' })).json()).adSlots, undefined);
  const post = new Request('https://example.test/x', { method: 'POST' });
  assert.equal((await (await lower.fetch(post, { method: undefined })).json()).adSlots, undefined);
  assert.ok((await (await lower.fetch(post, { method: 'get' })).json()).adSlots);
  const inherited = Object.create({ method: 'post' });
  assert.equal((await (await lower.fetch('/x', inherited)).json()).adSlots, undefined);
  lower.Request = class extends Request {};
  assert.equal((await (await lower.fetch(post)).json()).adSlots, undefined);
}

// json-prune-xhr-response: text and json response types.
{
  const context = page('{}');
  context.zephiumJsonPruneXhrResponse('adPlacements adSlots', '', 'propsToMatch', '/\\/player(?:\\?.+)?$/');
  const request = (url, responseType) => {
    const xhr = new context.XMLHttpRequest();
    xhr.open('POST', url);
    xhr.responseType = responseType;
    xhr.readyState = 4;
    xhr.body = JSON.stringify(player());
    return xhr;
  };
  const textual = request('https://www.youtube.com/youtubei/v1/player?key=1', '');
  assert.deepEqual(Object.keys(JSON.parse(textual.responseText)), ['playabilityStatus', 'playerAds', 'streamingData']);
  assert.equal(textual.response, textual.responseText);
  const json = request('https://www.youtube.com/youtubei/v1/player', 'json');
  assert.deepEqual(Object.keys(json.response), ['playabilityStatus', 'playerAds', 'streamingData']);
  const untouched = request('https://www.youtube.com/youtubei/v1/next', '');
  assert.ok(JSON.parse(untouched.responseText).adPlacements);
  const early = request('https://www.youtube.com/youtubei/v1/player', '');
  early.readyState = 3;
  assert.ok(JSON.parse(early.responseText).adPlacements);
  const lower = page('{}');
  lower.zephiumJsonPruneXhrResponse('adSlots', '', 'propsToMatch', 'method:POST');
  const posted = new lower.XMLHttpRequest();
  posted.open('post', '/player');
  posted.responseType = '';
  posted.readyState = 4;
  posted.body = JSON.stringify(player());
  assert.equal(JSON.parse(posted.responseText).adSlots, undefined);
}

// The text replacer: `*`, strings and regular expressions as String.prototype.replace, and `includes`.
{
  const context = page('{}');
  const edit = (pattern, replacement, text, ...options) => context.zephiumTextReplacer(pattern, replacement, options)(text);
  assert.equal(edit('*', '', 'anything'), '');
  assert.equal(edit('*', '{}', 'anything'), '{}');
  assert.equal(edit('"adSlots"', '"no_ads"', '{"adSlots":[],"x":{"adSlots":1}}'), '{"no_ads":[],"x":{"adSlots":1}}');
  assert.equal(edit('/"ad\\w+"/g', '"no_ads"', '{"adSlots":1,"adPlacements":2}'), '{"no_ads":1,"no_ads":2}');
  assert.equal(edit('/A(b)/i', '$1$1', 'xaby'), 'xbby');
  assert.equal(edit('absent', 'x', 'text'), null);
  assert.equal(edit('a', 'b', 'a', 'includes', 'zzz'), null);
  assert.equal(edit('a', 'b', 'a z', 'includes', '/z$/'), 'b z');
  assert.equal(context.zephiumTextReplacer('', 'x', []), null);
  assert.equal(context.zephiumTextReplacer('/(/', 'x', []), null);
  // One expression serves every response: a sticky or global one starts each from the beginning.
  for (const pattern of ['/a/y', '/a/g']) {
    const reused = context.zephiumTextReplacer(pattern, 'b', []);
    assert.equal(reused('ab'), 'bb', pattern);
    assert.equal(reused('ab'), 'bb', pattern);
  }
}

// A player response shaped like YouTube's, as text, for the replace scriptlets.
const playerText = () => JSON.stringify({
  responseContext: { serviceTrackingParams: [] },
  playabilityStatus: { status: 'OK' },
  streamingData: { formats: [{ itag: 18 }] },
  adPlacements: [{ adPlacementRenderer: { config: { adPlacementConfig: { kind: 'AD_PLACEMENT_KIND_START' } }, adSlotLoggingData: { serializedSlotAdServingDataEntry: 'EAE' } } }],
  adSlots: [{ adSlotRenderer: { adSlotMetadata: { slotType: 'SLOT_TYPE_PLAYER_BYTES' } } }],
  adBreakHeartbeatParams: 'Q0FB',
  videoDetails: { videoId: 'dQw0000000A', title: 'A' },
});

// trusted-replace-fetch-response: the rules' own patterns, only on matching requests, keeping the address.
{
  const context = page(playerText());
  context.zephiumTrustedReplaceFetchResponse('"adPlacements"', '"no_ads"', 'player?');
  const edited = await context.fetch('https://www.youtube.com/youtubei/v1/player?prettyPrint=false', { method: 'POST' });
  assert.equal(edited.url, 'https://www.youtube.com/youtubei/v1/player?prettyPrint=false');
  assert.equal(edited.status, 200);
  const body = await edited.json();
  assert.equal(body.adPlacements, undefined);
  assert.ok(body.no_ads && body.adSlots && body.streamingData);
  assert.ok((await (await context.fetch('https://www.youtube.com/youtubei/v1/next')).json()).adPlacements);
  const both = page(playerText());
  both.zephiumTrustedReplaceFetchResponse('"adPlacements"', '"no_ads"', 'player?');
  both.zephiumTrustedReplaceFetchResponse('"adSlots"', '"no_ads"', 'player?');
  const keys = Object.keys(await (await both.fetch('/youtubei/v1/player?key=1')).json());
  assert.ok(!keys.includes('adPlacements') && !keys.includes('adSlots') && keys.includes('videoDetails'));
  const named = page(playerText());
  named.zephiumTrustedReplaceFetchResponse('*', '', 'method:/GET|HEAD/');
  assert.equal(await (await named.fetch('/x', { method: 'GET' })).text(), '');
  assert.ok((await (await named.fetch('/x', { method: 'POST' })).json()).adSlots);
  const gated = page(playerText());
  gated.zephiumTrustedReplaceFetchResponse('"adSlots"', '"no_ads"', '', 'includes', 'notInThisBody');
  assert.ok((await (await gated.fetch('/player')).json()).adSlots);
  const untouched = page(playerText());
  untouched.zephiumTrustedReplaceFetchResponse('', 'x', 'player');
  assert.ok((await (await untouched.fetch('/player')).json()).adSlots);
  // A URL-only call is a GET, and a method fetch() normalizes matches in upper case.
  const methods = page(playerText());
  methods.zephiumTrustedReplaceFetchResponse('"adSlots"', '"no_ads"', 'method:GET');
  assert.equal((await (await methods.fetch('/x')).json()).adSlots, undefined);
  const posted = page(playerText());
  posted.zephiumTrustedReplaceFetchResponse('"adSlots"', '"no_ads"', 'method:POST');
  assert.equal((await (await posted.fetch('/x', { method: 'post' })).json()).adSlots, undefined);
  assert.ok((await (await posted.fetch('/x', { method: 'patch' })).json()).adSlots);
  // A request from another realm is known by its tag, not its prototype.
  const foreign = page(playerText());
  foreign.zephiumTrustedReplaceFetchResponse('"adSlots"', '"no_ads"', 'player?');
  const request = { url: 'https://www.youtube.com/youtubei/v1/player?key=1', method: 'POST', [Symbol.toStringTag]: 'Request' };
  assert.equal((await (await foreign.fetch(request)).json()).adSlots, undefined);
  // Copies of the edited response, and copies of those, keep its address.
  const copied = await foreign.fetch('https://www.youtube.com/youtubei/v1/player?key=2');
  assert.equal(copied.clone().url, 'https://www.youtube.com/youtubei/v1/player?key=2');
  assert.equal(copied.clone().clone().url, 'https://www.youtube.com/youtubei/v1/player?key=2');
  assert.equal((await copied.clone().json()).adSlots, undefined);
}

// trusted-replace-xhr-response: the rules' regular expressions on text and json responses.
{
  const request = (context, url, responseType) => {
    const xhr = new context.XMLHttpRequest();
    xhr.open('POST', url);
    xhr.responseType = responseType;
    xhr.readyState = 4;
    xhr.body = playerText();
    return xhr;
  };
  const cut = page('{}');
  cut.zephiumTrustedReplaceXhrResponse('/"adPlacements.*?("adSlots"|"adBreakHeartbeatParams")/gms', '$1', '/\\/player(?:\\?.+)?$/');
  const textual = request(cut, 'https://www.youtube.com/youtubei/v1/player?key=1', '');
  assert.deepEqual(Object.keys(JSON.parse(textual.responseText)),
    ['responseContext', 'playabilityStatus', 'streamingData', 'adSlots', 'adBreakHeartbeatParams', 'videoDetails']);
  assert.equal(textual.response, textual.responseText);
  const json = request(cut, 'https://www.youtube.com/youtubei/v1/player', 'json');
  assert.equal(json.response.adPlacements, undefined);
  assert.equal(json.response.videoDetails.videoId, 'dQw0000000A');
  assert.ok(JSON.parse(request(cut, 'https://www.youtube.com/youtubei/v1/next', '').responseText).adPlacements);
  const early = request(cut, 'https://www.youtube.com/youtubei/v1/player', '');
  early.readyState = 3;
  assert.ok(JSON.parse(early.responseText).adPlacements);
  // The other rule takes the placements out with what follows them, up to the closing bracket.
  const whole = page('{}');
  whole.zephiumTrustedReplaceXhrResponse('/"adPlacements.*?([A-Z]"\\}|"\\}{2,4})\\}\\],/', '', '/playlist\\?list=|\\/player(?:\\?.+)?$|watch\\?[tv]=/');
  const pruned = JSON.parse(request(whole, 'https://www.youtube.com/youtubei/v1/player', '').responseText);
  assert.equal(pruned.adPlacements, undefined);
  assert.ok(pruned.adSlots && pruned.videoDetails);
  // An edit that leaves a json response unparsable keeps the original.
  const broken = page('{}');
  broken.zephiumTrustedReplaceXhrResponse('*', '{', '');
  assert.ok(request(broken, '/player', 'json').response.adSlots);
  // A lower-case method open() normalizes still matches, and responseText of json still throws.
  const typed = page('{}');
  typed.zephiumTrustedReplaceXhrResponse('"adSlots"', '"no_ads"', 'method:POST');
  const lower = new typed.XMLHttpRequest();
  lower.open('post', '/player');
  lower.responseType = '';
  lower.readyState = 4;
  lower.body = playerText();
  assert.equal(JSON.parse(lower.responseText).adSlots, undefined);
  const asJson = request(typed, '/player', 'json');
  assert.throws(() => asJson.responseText, { name: 'InvalidStateError' });
  assert.equal(asJson.response.adSlots, undefined);
}

// no-xhr-if: matching requests never leave and complete with the directive's body.
{
  const task = () => new Promise((resolve) => setTimeout(resolve, 0));
  const later = (handler, delay) => setTimeout(handler, delay);
  const context = page('{}');
  context.setTimeout = later;
  context.zephiumNoXhrIf('/\\/api\\/stats\\/atr\\?.+&docid=/ method:POST');
  const sent = [];
  context.XMLHttpRequest.prototype.send = new Proxy(context.XMLHttpRequest.prototype.send, {});
  const open = (method, url, responseType = '') => {
    const xhr = new context.XMLHttpRequest();
    xhr.responseType = responseType;
    xhr.addEventListener('load', () => sent.push(['load', url]));
    xhr.open(method, url);
    return xhr;
  };
  const atr = open('POST', 'https://www.youtube.com/api/stats/atr?ns=yt&rt=1.0&docid=abc');
  const events = [];
  for (const type of ['readystatechange', 'load', 'loadend']) {
    atr.addEventListener(type, () => events.push(type));
  }
  atr.send('body');
  assert.deepEqual(events, []);
  // Like a native request, it completes from a later task, not a microtask.
  await Promise.resolve();
  assert.deepEqual(events, []);
  await task();
  assert.deepEqual(events, ['readystatechange', 'load', 'loadend']);
  assert.throws(() => atr.send(), { name: 'InvalidStateError' });
  assert.equal(atr.readyState, 4);
  assert.equal(atr.status, 200);
  assert.equal(atr.responseText, '');
  assert.equal(atr.responseURL, 'https://www.youtube.com/api/stats/atr?ns=yt&rt=1.0&docid=abc');
  // A relative address is matched as written and reported resolved, without its fragment.
  const relative = page('{}');
  relative.setTimeout = later;
  relative.document = { baseURI: 'https://www.youtube.com/watch?v=1' };
  relative.zephiumNoXhrIf('/^\\/api\\/stats\\/qoe/');
  const qoe = new relative.XMLHttpRequest();
  qoe.open('GET', '/api/stats/qoe?x=1#frag', false);
  qoe.send();
  assert.equal(qoe.responseURL, 'https://www.youtube.com/api/stats/qoe?x=1');
  for (const flag of [false, 0, null, '', undefined]) {
    const xhr = new context.XMLHttpRequest();
    const seen = [];
    for (const type of ['readystatechange', 'load', 'loadend']) {
      xhr.addEventListener(type, () => seen.push(type));
    }
    xhr.open('POST', 'https://www.youtube.com/api/stats/atr?ns=yt&docid=abc', flag);
    xhr.send();
    assert.deepEqual(seen, ['readystatechange', 'load', 'loadend']);
  }
  const get = open('GET', 'https://www.youtube.com/api/stats/atr?ns=yt&docid=abc');
  get.send();
  await task();
  assert.equal(get.readyState, undefined);
  // open() sends a lower-case POST as POST.
  const lower = open('post', 'https://www.youtube.com/api/stats/atr?ns=yt&docid=abc');
  lower.send();
  await task();
  assert.equal(lower.status, 200);
  // An abort before completion ends it; so does a listener that opens the request again.
  const aborted = open('POST', 'https://www.youtube.com/api/stats/atr?ns=yt&docid=abc');
  const abortedEvents = [];
  aborted.addEventListener('load', () => abortedEvents.push('load'));
  aborted.send();
  aborted.abort();
  await task();
  assert.deepEqual(abortedEvents, []);
  assert.equal(aborted.status, undefined);
  const reopened = open('POST', 'https://www.youtube.com/api/stats/atr?ns=yt&docid=abc');
  const reopenedEvents = [];
  reopened.addEventListener('readystatechange', () => {
    reopenedEvents.push('readystatechange');
    reopened.open('GET', 'https://www.youtube.com/next');
  });
  reopened.addEventListener('load', () => reopenedEvents.push('load'));
  reopened.send();
  await task();
  assert.deepEqual(reopenedEvents, ['readystatechange']);
  // One response object per type, and responseText only for text.
  const objects = page('{}');
  objects.setTimeout = later;
  objects.zephiumNoXhrIf('ads.js', 'emptyObj');
  const typed = new objects.XMLHttpRequest();
  typed.responseType = 'json';
  typed.open('GET', 'https://cdn.test/ads.js');
  typed.send();
  await task();
  assert.equal(typeof typed.response, 'object');
  assert.equal(typed.response, typed.response);
  assert.throws(() => typed.responseText, { name: 'InvalidStateError' });
  typed.responseType = 'text';
  assert.equal(typed.response, '{}');
  assert.equal(typed.responseText, '{}');
  const directive = (value, responseType = '') => {
    const other = page('{}');
    other.zephiumNoXhrIf('ads.js !example.com', value);
    const xhr = new other.XMLHttpRequest();
    xhr.responseType = responseType;
    xhr.open('GET', 'https://cdn.test/ads.js', false);
    xhr.send();
    return xhr.response;
  };
  assert.equal(directive(''), '');
  assert.equal(directive('true').length, 10);
  assert.equal(directive('emptyObj'), '{}');
  assert.equal(JSON.stringify(directive('emptyArr', 'json')), '[]');
  assert.equal(directive('length:5-7').length >= 5, true);
  assert.equal(directive('war:noop-vast3.xml'), '');
  const negated = page('{}');
  negated.zephiumNoXhrIf('ads.js !example.com');
  const kept = new negated.XMLHttpRequest();
  kept.open('GET', 'https://example.com/ads.js', false);
  kept.send();
  assert.equal(kept.readyState, undefined);
  const silent = page('{}');
  silent.zephiumNoXhrIf();
  assert.equal(Object.getOwnPropertyDescriptor(silent.XMLHttpRequest.prototype, 'status'), undefined);
}

// trusted-prevent-dom-bypass: a frame inserted by the named method uses the parent's patched function.
{
  const parent = page('{}');
  const frameWindow = vm.createContext({ fetch: async () => 'frame', JSON });
  vm.runInContext('this.fetch = fetch; this.JSON = JSON;', frameWindow);
  // Each querySelectorAll accepts only its own kind of receiver, as the DOM's do.
  class FakeElement {
    constructor(children = []) { this.children = children; }
    querySelectorAll() {
      if (!(this instanceof FakeElement)) { throw new TypeError('Illegal invocation'); }
      return this.children;
    }
  }
  class FakeFrame extends FakeElement {
    constructor(view) { super(); this.contentWindow = null; this.view = view; }
  }
  class FakeFragment {
    constructor(children) { this.children = children; }
    querySelectorAll() {
      if (!(this instanceof FakeFragment)) { throw new TypeError('Illegal invocation'); }
      return this.children;
    }
  }
  // Inserting a fragment moves its children out of it, as the DOM does.
  const makeNode = () => {
    const Node = function Node(connected = true) { this.connected = connected; };
    Object.defineProperty(Node.prototype, 'isConnected', { get() { return this.connected; } });
    Node.prototype.appendChild = function appendChild(child) {
      const inner = child instanceof FakeFragment ? FakeFragment : FakeElement;
      for (const frame of this.connected ? [child, ...inner.prototype.querySelectorAll.call(child)] : []) {
        if (frame instanceof FakeFrame) { frame.contentWindow = frame.view; }
      }
      if (child instanceof FakeFragment) { child.children = []; }
      return child;
    };
    return Node;
  };
  const dom = { HTMLElement: FakeElement, Element: FakeElement, DocumentFragment: FakeFragment };
  const Node = makeNode();
  Object.assign(parent, { Node, ...dom });
  parent.fetch = new Proxy(parent.fetch, { apply: () => Promise.resolve('patched') });
  parent.zephiumTrustedPreventDomBypass('Node.prototype.appendChild', 'fetch');
  const frame = new FakeFrame(frameWindow);
  new Node().appendChild(frame);
  assert.equal(await frameWindow.fetch('/youtubei/v1/player'), 'patched');
  // A dotted target, on a frame inside the inserted element.
  const parsing = page('{}');
  const ParsingNode = makeNode();
  Object.assign(parsing, { Node: ParsingNode, ...dom });
  vm.runInContext('JSON.parse = new Proxy(JSON.parse, { apply: () => "parent" });', parsing);
  parsing.zephiumTrustedPreventDomBypass('Node.prototype.appendChild', 'JSON.parse');
  const nestedWindow = vm.createContext({});
  const nested = new FakeFrame(vm.runInContext('globalThis', nestedWindow));
  new ParsingNode().appendChild(new FakeElement([nested]));
  assert.equal(vm.runInContext('JSON.parse("1")', nestedWindow), 'parent');
  // A frame inside a fragment, which the insertion empties.
  const fragmentWindow = vm.createContext({});
  const inFragment = new FakeFrame(vm.runInContext('globalThis', fragmentWindow));
  new ParsingNode().appendChild(new FakeFragment([inFragment]));
  assert.equal(vm.runInContext('JSON.parse("1")', fragmentWindow), 'parent');
  // A named control shadowing querySelectorAll on the inserted node changes nothing.
  const shadowedWindow = vm.createContext({});
  const shadowed = new FakeElement([new FakeFrame(vm.runInContext('globalThis', shadowedWindow))]);
  shadowed.querySelectorAll = () => { throw new Error('a form control'); };
  new ParsingNode().appendChild(shadowed);
  assert.equal(vm.runInContext('JSON.parse("1")', shadowedWindow), 'parent');
  // A detached receiver gives its frames no window, so nothing is scanned.
  const detached = new FakeElement([new FakeFrame(vm.createContext({}))]);
  let scanned = 0;
  const counted = detached.children[0];
  Object.defineProperty(counted, 'contentWindow', { get() { scanned++; return null; }, configurable: true });
  new ParsingNode(false).appendChild(detached);
  assert.equal(scanned, 0);
  const whole = page('{}');
  const WholeNode = makeNode();
  Object.assign(whole, { Node: WholeNode, ...dom, document: {} });
  whole.zephiumTrustedPreventDomBypass('Node.prototype.appendChild');
  const replaced = new FakeFrame(vm.createContext({}));
  new WholeNode().appendChild(replaced);
  assert.equal(replaced.contentWindow, vm.runInContext('globalThis', whole));
  assert.equal(replaced.contentDocument, whole.document);
  const missing = page('{}');
  missing.zephiumTrustedPreventDomBypass('No.such.method', 'fetch');
}

// Timer boosters: the needle, the exact delay or `*`, and the 50x bound.
{
  const context = page('{}');
  context.zephiumSetTimeoutBooster('[native code]', '17000', '0.001');
  vm.runInContext(`setTimeout(Function.prototype.bind.call(() => {}, null), 17000);
    setTimeout(() => {}, 17000);
    setTimeout(Function.prototype.bind.call(() => {}, null), 16000);`, context);
  assert.deepEqual(context.timers, [['timeout', 340], ['timeout', 17000], ['timeout', 16000]]);
  const any = page('{}');
  any.zephiumSetIntervalBooster('', '*', '');
  vm.runInContext('setInterval(() => {}, 4000)', any);
  assert.deepEqual(any.timers, [['interval', 200]]);
  const defaults = page('{}');
  defaults.zephiumSetTimeoutBooster();
  vm.runInContext('setTimeout(() => {}, 1000); setTimeout(() => {}, 999)', defaults);
  assert.deepEqual(defaults.timers, [['timeout', 50], ['timeout', 999]]);
  const slower = page('{}');
  slower.zephiumSetTimeoutBooster('', '*', '200');
  vm.runInContext('setTimeout(() => {}, 10)', slower);
  assert.deepEqual(slower.timers, [['timeout', 500]]);
}

// Object edits: the queries the compiler admits, as edit-queries.json lists them for both readers.
{
  const context = page('{}');
  const queries = JSON.parse(readFileSync(new URL('edit-queries.json', import.meta.url), 'utf8'));
  for (const query of queries.accepted) {
    assert.notEqual(context.zephiumObjectEditor(query), undefined, query);
  }
  for (const query of queries.rejected) {
    assert.equal(context.zephiumObjectEditor(query), undefined, query);
  }
}

// trusted-edit-inbound-object: today's YouTube rules on the objects the player stringifies.
{
  const queries = JSON.parse(readFileSync(new URL('edit-queries.json', import.meta.url), 'utf8')).accepted.slice(0, 7);
  const context = page('{}');
  for (const query of queries) {
    context.zephiumTrustedEditInboundObject('JSON.stringify', '0', query);
  }
  const stringify = vm.runInContext('JSON.stringify', context);
  const agent = (marker) => `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7${marker === '' ? '' : `; ${marker}`}) AppleWebKit/537.36`;
  const request = (marker) => ({
    context: { client: { clientName: 'WEB', clientScreen: 'WATCH', userAgent: agent(marker) } },
    playbackContext: { contentPlaybackContext: { lactMilliseconds: '-1', referer: 'https://www.youtube.com/' } },
    attestationRequest: { omitBotguardData: true },
    videoId: 'abc',
  });
  const edited = (marker) => {
    const body = request(marker);
    const before = Date.now();
    const text = stringify(body);
    assert.deepEqual(JSON.parse(text), body);
    const lact = body.playbackContext.contentPlaybackContext.lactMilliseconds;
    if (lact !== '-1') {
      assert.match(lact, /^[0-9]+$/);
      assert.ok(Number(lact) >= before && Number(lact) <= Date.now());
      body.playbackContext.contentPlaybackContext.lactMilliseconds = 'now';
    }
    return body;
  };
  const expected = (marker, change) => {
    const body = request(marker);
    change(body.context.client, body.playbackContext.contentPlaybackContext, body);
    return body;
  };
  const reload = 'https://www.youtube.com/#reloadxhr';
  assert.deepEqual(edited('channel'), expected('channel', (client, playback) => {
    client.clientScreen = 'CHANNEL';
    Object.assign(playback, { lactMilliseconds: 'now', referer: reload });
  }));
  assert.deepEqual(edited('lactmilli'), expected('lactmilli', (client, playback, body) => {
    body.params = '8AUB';
    Object.assign(playback, { lactMilliseconds: 'now', referer: reload });
  }));
  assert.deepEqual(edited('yahi'), expected('yahi', (client, playback, body) => {
    body.params = 'YAHI';
    playback.referer = reload;
  }));
  assert.deepEqual(edited('inline'), expected('inline', (client, playback) => {
    Object.assign(playback, { isInlinePlaybackNoAd: true, lactMilliseconds: 'now', referer: reload });
  }));
  assert.deepEqual(edited('eafg'), expected('eafg', (client, playback) => {
    playback.referer = reload;
  }));
  assert.deepEqual(edited(''), request(''));
  const next = request('channel');
  delete next.attestationRequest;
  stringify(next);
  assert.equal(next.context.client.clientScreen, 'WATCH');
  const twice = request('yahi');
  stringify(twice);
  stringify(twice);
  assert.equal(twice.playbackContext.contentPlaybackContext.referer, reload);
  const comment = { createCommentParams: 'x', context: { client: { userAgent: agent('channel') } } };
  stringify(comment);
  assert.equal(comment.context.client.userAgent, agent(''));
  assert.equal(stringify([1, 'a']), '[1,"a"]');
  assert.match(vm.runInContext('String(JSON.stringify)', context), /native code/);
}

// The v2 grammar: removal, filters, regular-expression keys, quantifiers and assignments.
{
  const context = page('{}');
  const edit = (query, value) => {
    const editor = context.zephiumObjectEditor(query);
    assert.notEqual(editor, undefined, query);
    editor(value);
    return value;
  };
  const store = () => ({ store: { bicycle: { price: 19 }, book: [{ price: 8, author: 'Rob' }, { price: 22, author: 'Evelyn' }, { price: 9, author: 'Herman' }] } });
  assert.deepEqual(edit('v2:$..book[?@.price<10]', store()).store.book, [{ price: 22, author: 'Evelyn' }]);
  assert.deepEqual(edit('v2:$..book[?@.price>20].price=0', store()).store.book.map((book) => book.price), [8, 0, 9]);
  assert.deepEqual(edit('v2:$..book[?@.author^="E"]', store()).store.book.length, 2);
  assert.deepEqual(edit('v2:$..book[?@.author=/R/]', store()).store.book.map((book) => book.author), ['Evelyn', 'Herman']);
  assert.deepEqual(edit('v2:$.store.bicycle{0};$..book[?@.price<10]', store()), store());
  assert.deepEqual(edit('v2:$.store.bicycle;$..book[?@.price<10]', store()).store.book.length, 1);
  assert.deepEqual(edit('v2:$../^b/..price', store()), { store: { bicycle: {}, book: [{ author: 'Rob' }, { author: 'Evelyn' }, { author: 'Herman' }] } });
  assert.deepEqual(edit('$..book[-1]', store()).store.book.length, 2);
  assert.deepEqual(edit('v2:$.store+={"open":true}', store()).store.open, true);
  assert.deepEqual(edit('v2:$.store.book[0].author=repl({"pattern":"o","replacement":"0"})', store()).store.book[0].author, 'R0b');
  assert.deepEqual(edit('v2:$.missing=1', store()), store());
  assert.equal(context.zephiumObjectEditor('v2:$.a=call([null,"alert","x"])'), undefined);
  // Every entry looked at counts against the budget: a selector over a huge
  // object gives up unedited, while an index or a name is read directly.
  const wide = Object.fromEntries(Array.from({ length: 20000 }, (_, at) => [`k${at}`, at]));
  assert.equal(context.zephiumObjectEditor('v2:$./^k1$/=0')(wide), false);
  assert.equal(wide.k1, 1);
  assert.equal(context.zephiumObjectEditor('v2:$./^k1$/=0')({ k1: 1, k2: 2 }), true);
  const long = { list: Array.from({ length: 20000 }, (_, at) => at), k: 1 };
  assert.equal(context.zephiumObjectEditor('v2:$.list[1]=0')(long), true);
  assert.equal(long.list[1], 0);
}

// zephium-player-marker: marks the client after ytcfg.set, moves on from a hold, and leaves ads, started videos and Premium alone.
{
  const AGENT = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36';
  const marked = (marker) => AGENT.replace(') AppleWebKit', `; ${marker}) AppleWebKit`);
  // A response to a request the quick fixes edited carries their tag in its tracking URL.
  const HOLD = { buffer_health_seconds: '0.00 s', resolution: '0x0', debug_info: 'USDAI, SABR, s:49' };
  const PLAYING = { buffer_health_seconds: '4.20 s', resolution: '1280x720', debug_info: 'USDAI, SABR, s:49' };
  const TAGGED = { playabilityStatus: { status: 'OK' }, playbackTracking: { videostatsPlaybackUrl: { baseUrl: 'https://www.youtube.com/api/stats/playback?referrer=https%3A%2F%2Fwww.youtube.com%2F%23reloadxhr' } } };
  const EVENT = 'onSnackbarMessage';
  const youtube = ({ premium = 'ytInitialData.logo=PREMIUM', readyState = 'complete', search = '', prelude = '', pathname = '/watch' } = {}) => {
    const listeners = {};
    const intervals = new Map();
    let intervalId = 0;
    const every = (delay) => [...intervals.values()].find((entry) => entry.delay === delay)?.handler;
    const makePlayer = () => ({
      id: 'v1', time: 0, state: 3, loads: [], response: { playabilityStatus: { status: 'OK' } },
      stats: { ...HOLD }, events: {},
      addEventListener(type, handler) { (this.events[type] ??= []).push(handler); },
      getVideoData() { return { video_id: this.id }; },
      getPlayerState() { return this.state; },
      getCurrentTime() { return this.time; },
      getStatsForNerds() { return this.stats; },
      getPlayerResponse() { return this.response; },
      loadVideoById(id, start) { this.loads.push([id, start]); this.response = TAGGED; },
    });
    const page = { player: makePlayer() };
    const context = {
      console,
      URLSearchParams,
      location: { pathname, search },
      document: {
        readyState,
        visibilityState: 'visible',
        addEventListener: (type, handler) => { (listeners[type] ??= []).push(handler); },
        getElementById: (id) => (id === 'movie_player' ? page.player : null),
      },
      setInterval: (handler, delay) => { assert.ok(delay === 250 || delay === 50, String(delay)); intervals.set(++intervalId, { handler, delay }); return intervalId; },
      clearInterval: (id) => { intervals.delete(id); },
      clock: 0,
    };
    vm.createContext(context);
    vm.runInContext(files.map(source).join('\n'), context);
    vm.runInContext('Date.now = () => clock;', context);
    vm.runInContext(prelude, context);
    context.zephiumPlayerMarker('channel lactmilli yahi inline', 'buffer_health_seconds=0.00 s|resolution=0x0', 'debug_info^=SSAP, AD', '1000', premium, 'answer/3037019', 'playbackTracking.videostatsPlaybackUrl.baseUrl*=reloadxhr', EVENT);
    vm.runInContext(`var ytcfg = { data_: {}, get(key) { return this.data_[key]; }, set(values) { Object.assign(this.data_, values); } };
      ytcfg.set({ INNERTUBE_CONTEXT: { client: { clientName: 'WEB', userAgent: ${JSON.stringify(AGENT)} } } });`, context);
    const agent = () => vm.runInContext('ytcfg.get("INNERTUBE_CONTEXT").client.userAgent', context);
    const at = (ms) => { context.clock = ms; every(250)?.(); };
    const fire = (type) => listeners[type]?.forEach((handler) => handler());
    // The 50 ms look for the player, and the player's hold event.
    const find = () => every(50)?.();
    const signal = () => page.player.events[EVENT]?.forEach((handler) => handler(1));
    return {
      context, agent, at, fire, find, signal, makePlayer,
      get player() { return page.player; },
      set player(value) { page.player = value; },
      watching: () => every(250) !== undefined,
      finding: () => every(50) !== undefined,
    };
  };

  // The page's own data was inlined, so no marker reached it: its hold is
  // retried with the same marker, and a hold on the edited request's data moves on.
  const page = youtube();
  assert.equal(page.agent(), marked('channel'));
  assert.ok(page.watching());
  page.at(0);
  page.at(999);
  assert.deepEqual(page.player.loads, []);
  page.at(1000);
  assert.equal(page.agent(), marked('channel'));
  assert.deepEqual(page.player.loads, [['v1', 0]]);
  page.at(2000);
  page.at(3000);
  assert.equal(page.agent(), marked('lactmilli'));
  assert.equal(page.player.loads.length, 2);
  // The marker that played is kept for the page's next video, and the old
  // player is not reloaded while the next one loads.
  page.fire('yt-navigate-start');
  assert.equal(page.agent(), marked('lactmilli'));
  page.at(3500);
  page.at(4600);
  assert.equal(page.player.loads.length, 2);
  page.fire('yt-navigate-finish');
  // Every marker held: the list starts over once, then the page is left unmarked.
  for (const [ms, marker] of [[4000, 'yahi'], [5000, 'inline'], [6000, 'channel'], [7000, 'lactmilli'], [8000, 'yahi'], [9000, 'inline']]) {
    page.at(ms);
    page.at(ms + 1000);
    assert.equal(page.agent(), marked(marker), marker);
  }
  page.at(10000);
  page.at(11000);
  assert.equal(page.agent(), AGENT);
  assert.equal(page.player.loads.length, 8);
  assert.ok(!page.watching());
  page.fire('yt-navigate-finish');
  assert.ok(!page.watching());

  // Data YouTube fetched ahead of a click is retried with the kept marker;
  // when no edited response ever shows the tag, no marker can help, so after
  // two retries the hold is left and the marker kept.
  const clicked = youtube();
  clicked.at(0);
  clicked.at(1000);
  clicked.at(2000);
  clicked.at(3000);
  assert.equal(clicked.agent(), marked('lactmilli'));
  Object.assign(clicked.player, { time: 0.5, state: 1, stats: PLAYING });
  clicked.at(3250);
  assert.ok(!clicked.watching());
  const untagged = { playabilityStatus: { status: 'OK' }, playbackTracking: { videostatsPlaybackUrl: { baseUrl: 'https://www.youtube.com/api/stats/playback?referrer=https%3A%2F%2Fwww.youtube.com%2F' } } };
  Object.assign(clicked.player, { id: 'v2', time: 0, state: 3, stats: HOLD, response: untagged });
  clicked.player.loadVideoById = function (id, start) { this.loads.push([id, start]); };
  clicked.fire('yt-navigate-finish');
  clicked.at(4000);
  clicked.at(5000);
  assert.equal(clicked.agent(), marked('lactmilli'));
  assert.deepEqual(clicked.player.loads.slice(2), [['v2', 0]]);
  clicked.at(6000);
  clicked.at(7000);
  assert.equal(clicked.agent(), marked('lactmilli'));
  assert.deepEqual(clicked.player.loads.slice(2), [['v2', 0], ['v2', 0]]);
  clicked.at(8000);
  clicked.at(9000);
  assert.equal(clicked.agent(), marked('lactmilli'));
  assert.equal(clicked.player.loads.length, 4);

  // A video nobody asked to play, or one in a hidden page, is never reloaded:
  // only a page in view whose player is trying to play can be held.
  for (const state of [-1, 2, 5]) {
    const idle = youtube();
    idle.player.state = state;
    for (let ms = 0; ms <= 5000; ms += 250) { idle.at(ms); }
    assert.deepEqual(idle.player.loads, [], `state ${state}`);
    assert.equal(idle.agent(), marked('channel'));
  }
  // An unstarted player whose video was asked to play is held, as when a
  // consent dialog stopped it and playback was asked for again; one whose
  // video is paused is not.
  for (const paused of [true, false]) {
    const stopped = youtube();
    stopped.player.state = -1;
    stopped.player.querySelector = (selector) => (selector === 'video' ? { paused } : null);
    for (let ms = 0; ms <= 1000; ms += 250) { stopped.at(ms); }
    assert.deepEqual(stopped.player.loads, paused ? [] : [['v1', 0]], `paused ${paused}`);
  }

  // A player this reloaded is unstarted until the new request is answered:
  // that wait is not a hold, so the marker is not moved on from it.
  const reloaded = youtube();
  reloaded.player.querySelector = (selector) => (selector === 'video' ? { paused: false } : null);
  reloaded.player.loadVideoById = function (id, start) { this.loads.push([id, start]); this.state = -1; };
  reloaded.at(0);
  reloaded.at(1000);
  assert.deepEqual(reloaded.player.loads, [['v1', 0]]);
  for (let ms = 1250; ms <= 3500; ms += 250) { reloaded.at(ms); }
  assert.equal(reloaded.player.loads.length, 1);
  assert.equal(reloaded.agent(), marked('channel'));
  // Once it buffers again, a hold counts as before.
  Object.assign(reloaded.player, { state: 3, response: TAGGED });
  reloaded.at(3750);
  reloaded.at(4750);
  assert.equal(reloaded.player.loads.length, 2);
  assert.equal(reloaded.agent(), marked('lactmilli'));

  // Once the reloaded player has started, a stop and a new request to play
  // count as a hold again.
  const resumed = youtube();
  resumed.player.querySelector = (selector) => (selector === 'video' ? { paused: false } : null);
  resumed.player.loadVideoById = function (id, start) { this.loads.push([id, start]); };
  resumed.at(0);
  resumed.at(1000);
  resumed.at(1250);
  resumed.player.state = -1;
  resumed.at(2250);
  assert.equal(resumed.player.loads.length, 2);

  // A seek during a hold moves the time but has not started the video.
  const sought = youtube();
  sought.at(0);
  sought.player.time = 30;
  sought.at(250);
  assert.ok(sought.watching());
  sought.at(1250);
  assert.deepEqual(sought.player.loads, [['v1', 0]]);

  // Playback asked for after watching ended is watched again.
  const late = youtube();
  late.player.state = -1;
  for (let ms = 0; ms <= 61000; ms += 1000) { late.at(ms); }
  assert.ok(!late.watching());
  late.player.state = 3;
  late.fire('play');
  assert.ok(late.watching());
  late.at(62000);
  late.at(63000);
  assert.deepEqual(late.player.loads, [['v1', 0]]);

  // Returning to a tab while a navigation is still in flight must not
  // reload the previous video, by either the poll or the player's event.
  for (const signal of [false, true]) {
    const returning = youtube();
    returning.find();
    returning.context.document.visibilityState = 'hidden';
    returning.fire('yt-navigate-start');
    returning.context.document.visibilityState = 'visible';
    returning.fire('visibilitychange');
    if (signal) { returning.signal(); }
    returning.at(250);
    returning.at(1250);
    assert.deepEqual(returning.player.loads, []);
    returning.player.id = 'v2';
    returning.fire('yt-navigate-finish');
    returning.at(1500);
    returning.at(2500);
    assert.deepEqual(returning.player.loads, [['v2', 0]]);
  }

  // A navigation that never finished guards the player only for a while,
  // and not past playback asked for again.
  const abandoned = youtube();
  abandoned.fire('yt-navigate-start');
  for (const ms of [0, 1000, 5000, 9750]) { abandoned.at(ms); }
  assert.deepEqual(abandoned.player.loads, []);
  abandoned.at(10000);
  abandoned.at(11000);
  assert.deepEqual(abandoned.player.loads, [['v1', 0]]);
  const replayed = youtube();
  replayed.fire('yt-navigate-start');
  replayed.at(0);
  replayed.fire('play');
  replayed.at(250);
  replayed.at(1250);
  assert.deepEqual(replayed.player.loads, [['v1', 0]]);

  // The player's hold event ends the wait at once when its stats show the
  // hold, under the same retry and marker rules as the poll.
  const announced = youtube();
  announced.find();
  assert.ok(!announced.finding());
  assert.equal(announced.player.events[EVENT].length, 1);
  announced.at(0);
  announced.signal();
  assert.deepEqual(announced.player.loads, [['v1', 0]]);
  assert.equal(announced.agent(), marked('channel'));

  // Normal stats, or a player that is not trying to play, are no hold.
  const normal = youtube();
  normal.find();
  Object.assign(normal.player, { state: 1, stats: PLAYING });
  normal.signal();
  Object.assign(normal.player, { state: 2, stats: HOLD });
  normal.signal();
  assert.deepEqual(normal.player.loads, []);
  // An unstarted player asked to play is left to the poll.
  const unstarted = youtube();
  unstarted.find();
  Object.assign(unstarted.player, { state: -1, querySelector: () => ({ paused: false }) });
  unstarted.at(0);
  unstarted.signal();
  assert.deepEqual(unstarted.player.loads, []);
  unstarted.at(1000);
  assert.deepEqual(unstarted.player.loads, [['v1', 0]]);

  // Not while a reload of its own is pending, and once per video: later
  // holds of that video wait for the poll.
  const pendingReload = youtube();
  pendingReload.find();
  pendingReload.at(0);
  pendingReload.at(1000);
  assert.equal(pendingReload.player.loads.length, 1);
  pendingReload.signal();
  assert.equal(pendingReload.player.loads.length, 1);
  pendingReload.at(1250);
  pendingReload.signal();
  assert.equal(pendingReload.player.loads.length, 2);
  pendingReload.at(1500);
  pendingReload.signal();
  assert.equal(pendingReload.player.loads.length, 2);
  pendingReload.at(2500);
  assert.equal(pendingReload.player.loads.length, 3);

  // A recreated player gets its own listener, from the look a navigation
  // starts or from the poll.
  const recreated = youtube();
  recreated.find();
  const first = recreated.player;
  recreated.player = recreated.makePlayer();
  recreated.fire('yt-navigate-finish');
  assert.ok(recreated.finding());
  recreated.find();
  assert.equal(recreated.player.events[EVENT].length, 1);
  assert.equal(first.events[EVENT].length, 1);
  recreated.signal();
  assert.deepEqual(recreated.player.loads, [['v1', 0]]);
  const polled = youtube();
  polled.player = polled.makePlayer();
  polled.at(0);
  assert.equal(polled.player.events[EVENT].length, 1);

  // A player whose API is not ready yet is looked for again.
  const unready = youtube();
  unready.player = { ...unready.makePlayer(), getPlayerState: undefined };
  unready.find();
  assert.ok(unready.finding());
  assert.equal(unready.player.events[EVENT], undefined);
  unready.player.getPlayerState = function () { return this.state; };
  unready.find();
  assert.ok(!unready.finding());
  assert.equal(unready.player.events[EVENT].length, 1);

  // A player found after its event was raised still has the poll.
  const missed = youtube();
  missed.player = { ...missed.makePlayer(), addEventListener: undefined };
  missed.find();
  assert.ok(missed.finding());
  missed.at(0);
  missed.at(999);
  assert.deepEqual(missed.player.loads, []);
  missed.at(1000);
  assert.deepEqual(missed.player.loads, [['v1', 0]]);

  // During a navigation the event acts for the next video, never the one left.
  const navigated = youtube();
  navigated.find();
  navigated.fire('yt-navigate-start');
  navigated.signal();
  assert.deepEqual(navigated.player.loads, []);
  navigated.player.id = 'v2';
  navigated.signal();
  assert.deepEqual(navigated.player.loads, [['v2', 0]]);

  // Leaving a video and coming back gives it the event again, as it gives
  // it its retries.
  const revisit = youtube();
  revisit.player.loadVideoById = function (id, start) { this.loads.push([id, start]); };
  revisit.find();
  for (const ms of [0, 1000, 2000, 3000, 4000, 5000]) { revisit.at(ms); }
  assert.equal(revisit.player.loads.length, 2);
  revisit.signal();
  assert.equal(revisit.player.loads.length, 2);
  revisit.fire('yt-navigate-start');
  revisit.player.id = 'v2';
  revisit.fire('yt-navigate-finish');
  revisit.at(5250);
  revisit.player.id = 'v1';
  revisit.at(5500);
  revisit.signal();
  assert.equal(revisit.player.loads.length, 3);

  // A page with no video looks for no player, unless a navigation may lead
  // to one; one that ends elsewhere stops the look.
  const home = youtube({ pathname: '/' });
  home.player = null;
  assert.ok(!home.finding());
  home.fire('yt-navigate-start');
  home.find();
  assert.ok(home.finding());
  home.fire('yt-navigate-finish');
  home.find();
  assert.ok(!home.finding());
  home.fire('yt-navigate-start');
  home.context.location.pathname = '/watch';
  home.fire('yt-navigate-finish');
  home.player = home.makePlayer();
  home.find();
  assert.ok(!home.finding());
  assert.equal(home.player.events[EVENT].length, 1);

  // A watch page can request playback and signal the hold between polls,
  // before DOMContentLoaded. A media event alone must never force a reload.
  for (const event of ['emptied', 'play', 'waiting']) {
    const direct = youtube({ readyState: 'loading' });
    direct.fire(event);
    assert.deepEqual(direct.player.loads, []);
    direct.signal();
    assert.deepEqual(direct.player.loads, [['v1', 0]], event);
    direct.fire('play');
    direct.fire('waiting');
    direct.signal();
    assert.equal(direct.player.events[EVENT].length, 1);
    assert.equal(direct.player.loads.length, 1);
  }

  // An event before watching began starts it.
  const beforeWatch = youtube({ readyState: 'loading' });
  beforeWatch.find();
  assert.ok(!beforeWatch.watching());
  beforeWatch.signal();
  assert.ok(beforeWatch.watching());
  assert.deepEqual(beforeWatch.player.loads, [['v1', 0]]);

  // Each video has its own allowance of same-marker retries.
  const revisited = youtube();
  revisited.player.loadVideoById = function (id, start) { this.loads.push([id, start]); };
  for (const ms of [0, 1000, 2000, 3000, 4000, 5000]) { revisited.at(ms); }
  assert.equal(revisited.player.loads.length, 2);
  revisited.fire('yt-navigate-start');
  Object.assign(revisited.player, { id: 'v2' });
  revisited.fire('yt-navigate-finish');
  revisited.at(6000);
  revisited.fire('yt-navigate-start');
  Object.assign(revisited.player, { id: 'v1' });
  revisited.fire('yt-navigate-finish');
  revisited.at(7000);
  revisited.at(8000);
  assert.deepEqual(revisited.player.loads.at(-1), ['v1', 0]);
  assert.equal(revisited.agent(), marked('channel'));

  const hidden = youtube();
  hidden.context.document.visibilityState = 'hidden';
  hidden.player.response = { playabilityStatus: { status: 'UNPLAYABLE', reason: 'answer/3037019' } };
  for (let ms = 0; ms <= 61000; ms += 1000) { hidden.at(ms); }
  assert.deepEqual(hidden.player.loads, []);
  assert.ok(!hidden.watching());
  // Shown after the watch window: it is watched again from then on.
  hidden.player.response = { playabilityStatus: { status: 'OK' } };
  hidden.context.document.visibilityState = 'visible';
  hidden.fire('visibilitychange');
  assert.ok(hidden.watching());
  hidden.at(62000);
  hidden.at(63000);
  assert.deepEqual(hidden.player.loads, [['v1', 0]]);

  // A page that has played keeps playing hidden, so its next video's hold is
  // real: a refused marker there moves on without the page being shown.
  const music = youtube();
  music.at(0);
  Object.assign(music.player, { state: 1, time: 0.5, stats: PLAYING });
  music.at(250);
  assert.ok(!music.watching());
  music.context.document.visibilityState = 'hidden';
  Object.assign(music.player, { id: 'v2', time: 0, state: -1, stats: HOLD, response: { playabilityStatus: { status: 'UNPLAYABLE', reason: 'answer/3037019' } } });
  music.fire('yt-navigate-finish');
  music.at(1000);
  assert.deepEqual(music.player.loads, [['v2', 0]]);
  assert.equal(music.agent(), marked('lactmilli'));
  // The refused marker's successor was asked for, so its hold moves on.
  music.player.state = 3;
  music.at(2000);
  music.at(3000);
  assert.deepEqual(music.player.loads, [['v2', 0], ['v2', 0]]);
  assert.equal(music.agent(), marked('yahi'));
  // A hidden page's next video, fetched ahead, keeps the marker that played.
  const next = youtube();
  for (const ms of [0, 1000, 2000, 3000]) { next.at(ms); }
  assert.equal(next.agent(), marked('lactmilli'));
  Object.assign(next.player, { time: 0.5, state: 1, stats: PLAYING });
  next.at(3250);
  next.context.document.visibilityState = 'hidden';
  Object.assign(next.player, { id: 'v2', time: 0, state: 3, stats: HOLD, response: { playabilityStatus: { status: 'OK' } } });
  next.fire('yt-navigate-finish');
  next.at(4000);
  next.at(5000);
  assert.equal(next.agent(), marked('lactmilli'));
  assert.deepEqual(next.player.loads.slice(2), [['v2', 0]]);

  // A playlist's video is reloaded through the playlist, so the player keeps
  // its list and place; a mix, which the player holds no list for, a list
  // whose place is another video, and a player that cannot reload a playlist
  // reload the video alone.
  const listed = (list, index, items, loadPlaylist) => {
    const page = youtube();
    page.player.time = 7;
    Object.assign(page.player, {
      playlists: [],
      getPlaylistId() { return list; },
      getPlaylistIndex() { return index; },
      getPlaylist() { return items; },
      loadPlaylist: loadPlaylist ?? function (options) { this.playlists.push(options); this.response = TAGGED; },
    });
    page.at(0);
    page.at(1000);
    return page.player;
  };
  const playlist = listed('PL1', 1, ['v0', 'v1', 'v2']);
  assert.equal(JSON.stringify(playlist.playlists), JSON.stringify([{ list: 'PL1', index: 1, startSeconds: 7 }]));
  assert.deepEqual(playlist.loads, []);
  for (const [list, index, items] of [[null, -1, undefined], ['PL1', 0, ['v0', 'v1']], ['PL1', 1, undefined]]) {
    const player = listed(list, index, items);
    assert.deepEqual(player.playlists, [], `${list} ${index}`);
    assert.deepEqual(player.loads, [['v1', 7]], `${list} ${index}`);
  }
  const failing = listed('PL1', 1, ['v0', 'v1'], () => { throw new Error('no playlist'); });
  assert.deepEqual(failing.loads, [['v1', 7]]);

  // A server-inserted ad is not a hold, and a video that has started is left alone.
  const ad = youtube();
  ad.player.stats = { ...ad.player.stats, debug_info: 'SSAP, AD, s:49' };
  for (let ms = 0; ms <= 5000; ms += 250) { ad.at(ms); }
  assert.equal(ad.agent(), marked('channel'));
  assert.deepEqual(ad.player.loads, []);
  ad.player.time = 0.5;
  ad.at(5250);
  assert.ok(!ad.watching());
  const started = youtube();
  started.player.stats = PLAYING;
  for (let ms = 0; ms <= 3000; ms += 250) { started.at(ms); }
  assert.deepEqual(started.player.loads, []);

  // YouTube's blocker error moves on at once; a URL start time is kept.
  const refused = youtube();
  refused.player.stats = {};
  refused.player.time = 42;
  refused.player.response = { playabilityStatus: { status: 'UNPLAYABLE', errorScreen: { text: 'see support.google.com/youtube/answer/3037019' } } };
  refused.at(0);
  assert.deepEqual(refused.player.loads, [['v1', 42]]);
  assert.equal(refused.agent(), marked('lactmilli'));
  // Even on data no marker reached, and again on the next.
  refused.player.response = { playabilityStatus: { status: 'UNPLAYABLE', errorScreen: { text: 'see support.google.com/youtube/answer/3037019' } } };
  refused.at(250);
  assert.equal(refused.agent(), marked('yahi'));

  // Premium is never marked, even before the first sample.
  const early = youtube({ prelude: 'var ytInitialData = { logo: "PREMIUM" };' });
  assert.equal(early.agent(), AGENT);
  // Premium is never marked; a fresh context from YouTube is marked again.
  const premium = youtube();
  vm.runInContext('var ytInitialData = { logo: "PREMIUM" };', premium.context);
  premium.at(0);
  assert.equal(premium.agent(), AGENT);
  assert.ok(!premium.watching());
  const fresh = youtube({ readyState: 'loading' });
  assert.ok(!fresh.watching());
  vm.runInContext(`ytcfg.set({ INNERTUBE_CONTEXT: { client: { userAgent: ${JSON.stringify(AGENT)} } } })`, fresh.context);
  assert.equal(fresh.agent(), marked('channel'));
  fresh.fire('DOMContentLoaded');
  assert.ok(fresh.watching());

  // A hyphenated marker is written as named; a name the page cannot write is skipped.
  {
    const context = { console, URLSearchParams, location: { pathname: '/watch', search: '' }, document: { readyState: 'complete', visibilityState: 'visible', addEventListener() {}, getElementById: () => null }, setInterval: () => 1, clearInterval() {} };
    vm.createContext(context);
    vm.runInContext(files.map(source).join('\n'), context);
    context.zephiumPlayerMarker('-x Upper lact-milli2 inline', 'buffer_health_seconds=0.00 s|resolution=0x0', '', '1000', 'a.b=c', '', 'a.b*=t');
    vm.runInContext(`var ytcfg = { data_: {}, get(key) { return this.data_[key]; }, set(values) { Object.assign(this.data_, values); } };
      ytcfg.set({ INNERTUBE_CONTEXT: { client: { userAgent: ${JSON.stringify(AGENT)} } } });`, context);
    assert.equal(vm.runInContext('ytcfg.get("INNERTUBE_CONTEXT").client.userAgent', context), marked('lact-milli2'));
  }

  // Arguments it cannot read leave the page untouched.
  const context = { console, URLSearchParams, document: { addEventListener() {} }, location: { pathname: '/watch', search: '' } };
  vm.createContext(context);
  vm.runInContext(files.map(source).join('\n'), context);
  for (const args of [
    ['', 'a=b', '', '1000', 'x=y', '', 'a*=t'],
    ['channel', 'nonsense', '', '1000', 'x=y', '', 'a*=t'],
    ['channel', 'a=b', '', 'soon', 'x=y', '', 'a*=t'],
    ['channel', 'a=b', '', '1000', 'premium', '', 'a*=t'],
    ['channel', 'a=b', '', '1000', 'x=y', '', 'a=t'],
    ['channel', 'a=b', '', '1000', 'x=y', ''],
    ['channel', 'a=b', '', '1000', 'x=y', '', 'a*=t', 'on-hold'],
  ]) {
    context.zephiumPlayerMarker(...args);
    assert.equal(Object.getOwnPropertyDescriptor(vm.runInContext('globalThis', context), 'ytcfg'), undefined, args.join(','));
  }
}

// The Fox rules contain unescaped commas in a callback. Keep the event
// type, handler and delay tests narrow even when split into separate args.
{
  const c = page('{}');
  const called = [];
  c.EventTarget = class { addEventListener(type, handler) { called.push([type, handler]); } };
  c.setTimeout = (fn, delay) => { called.push([delay, fn]); return 91; };
  const split = ['', 'G=null)', 'clearTimeout(K)', '!'];
  c.zephiumPreventListener('/load|error/', ...split);
  c.zephiumPreventTimeout(...split);
  const target = new c.EventTarget();
  function wall() { return (clear(), G=null), clearTimeout(K), !active; }
  function app() { return true; }
  target.addEventListener('load', wall);
  target.addEventListener('load', app);
  target.addEventListener('click', wall);
  assert.deepEqual(called, [['load', app], ['click', wall]]);
  assert.equal(c.setTimeout(wall, 1), 91);
  assert.notEqual(called.at(-1)[1], wall);
  c.setTimeout(app, 1);
  assert.equal(called.at(-1)[1], app);
  c.zephiumPreventTimeout('!other', '10-20');
  c.setTimeout(app, 20);
  assert.notEqual(called.at(-1)[1], app);
  c.setTimeout(app, 21);
  assert.equal(called.at(-1)[1], app);
  assert.equal(c.zephiumGuard('/(a+)+$/'), null);
}

{
  const c = page('{}');
  let observer, stopped = false, finish;
  c.MutationObserver = class {
    constructor(fn) { observer = fn; }
    observe() {}
    disconnect() { stopped = true; }
  };
  c.clearTimeout = () => {};
  c.document = { addEventListener(type, fn) { if (type === 'DOMContentLoaded') finish = fn; } };
  c.addEventListener = () => {};
  c.zephiumRemoveNodeText('script', '__apNoHold', 'excludes', 'preserve');
  c.zephiumReplaceNodeText('script', 'enabled=true', 'false');
  c.zephiumReplaceNodeText('script', 'page', 'runExternalCode()');
  c.zephiumReplaceNodeText('script', 'renderAd=', '//renderAd=');
  const insert = data => {
    const child = { nodeType: 3, data, length: data.length };
    const node = { nodeName: 'SCRIPT', firstChild: child };
    child.parentElement = node;
    child.nodeName = '#text';
    observer([{ addedNodes: [node] }, { addedNodes: [child] }]);
    return child.data;
  };
  assert.equal(insert('page();__apNoHold()'), '');
  assert.equal(insert('preserve __apNoHold'), 'preserve __apNoHold');
  assert.equal(insert('enabled=true'), 'false');
  assert.equal(insert('page'), 'page');
  assert.equal(insert('renderAd=true'), '//renderAd=true');
  finish();
  assert.ok(stopped);
  assert.equal(insert('__apNoHold'), '__apNoHold');
}

{
  const c = page('untouched');
  c.zephiumPreventFetch('tracking method:POST', 'emptyObj');
  c.zephiumPreventFetch('pixel !safe', 'length:10');
  const input = new Request('https://example.test/tracking', { method: 'POST', body: 'keep' });
  assert.equal(await (await c.fetch(input)).text(), '{}');
  assert.equal(input.bodyUsed, false);
  assert.equal(await (await c.fetch(input, {method: 'GET'})).text(), 'untouched');
  assert.equal((await (await c.fetch('/pixel')).text()).length, 10);
  assert.equal(await (await c.fetch('/pixel/safe')).text(), 'untouched');
  c.open = () => 42;
  c.zephiumPreventOpen('/adserver|example\\.com/');
  assert.equal(c.open('https://example.com/'), null);
  assert.equal(c.open('https://example.org/'), 42);
}

{
  const c = page('{}');
  c.document = { currentScript: null };
  c.zephiumAbortRead('late.ad');
  c.late = { ad: 10, value: 42 };
  assert.throws(() => c.late.ad, { name: 'ReferenceError' });
  assert.equal(c.late.value, 42);
  c.zephiumAbortWrite('tracking');
  assert.throws(() => { c.tracking = true; }, { name: 'ReferenceError' });
  c.zephiumAbortScript('late.value', 'check');
  assert.equal(c.late.value, 42);
  c.document.currentScript = { firstChild: { nodeType: 3, length: 5, data: 'check' } };
  assert.throws(() => c.late.value, { name: 'ReferenceError' });
}

// zephium-refuse-cookies: presses the refusal, tries again while the page does not listen, keeps the question out of sight meanwhile and shows one that stays.
{
  const asking = ({ listensAfter = 0, sends = false } = {}) => {
    const timers = new Map();
    let now = 0, ids = 0, look, presses = 0;
    const state = { shown: false, there: false };
    const question = { checkVisibility: () => state.shown };
    const button = {
      form: sends ? { hasAttribute: () => true } : null,
      click() {
        presses++;
        if (presses > listensAfter && !sends) {
          state.shown = false;
          look();
        }
      },
    };
    const document = {
      adoptedStyleSheets: ['the page\'s own'],
      querySelector: (selector) => (state.there ? (selector === 'q' ? question : button) : null),
    };
    const context = {
      document,
      CSSStyleSheet: class { replaceSync(text) { this.text = text; } },
      MutationObserver: class { constructor(seen) { look = seen; } observe() {} disconnect() { look = () => {}; } },
      setTimeout: (run, after) => { timers.set(++ids, [now + after, run]); return ids; },
      clearTimeout: (id) => timers.delete(id),
      addEventListener: (name, run) => { context.load = run; },
      removeEventListener() {},
    };
    context.self = context.top = context;
    vm.createContext(context);
    vm.runInContext(source('zephium-refuse-cookies.js'), context);
    context.zephiumRefuseCookies('q', 'b');
    return {
      presses: () => presses,
      hides: () => document.adoptedStyleSheets.length === 2,
      comes() { state.there = state.shown = true; look(); },
      loads: () => context.load(),
      wait(ms) {
        for (const until = now + ms; ;) {
          const due = [...timers].filter(([, [at]]) => at <= until).sort((a, b) => a[1][0] - b[1][0])[0];
          if (!due) { now = until; return; }
          timers.delete(due[0]);
          now = due[1][0];
          due[1][1]();
        }
      },
    };
  };
  const prompt = asking();
  assert.ok(prompt.hides(), 'out of sight before it is there');
  prompt.comes();
  assert.equal(prompt.presses(), 1);
  assert.ok(!prompt.hides(), 'nothing is left behind');
  prompt.wait(20000);
  assert.equal(prompt.presses(), 1);

  const slow = asking({ listensAfter: 2 });
  slow.comes();
  slow.wait(1000);
  assert.ok(slow.hides());
  slow.wait(1000);
  assert.equal(slow.presses(), 3);
  assert.ok(!slow.hides());

  const deaf = asking({ listensAfter: Infinity });
  deaf.comes();
  deaf.wait(20000);
  assert.equal(deaf.presses(), 4);
  assert.ok(!deaf.hides(), 'the person decides');

  const form = asking({ sends: true });
  form.comes();
  form.wait(3900);
  assert.equal(form.presses(), 1, 'what was sent is not sent again at once');
  form.wait(20000);
  assert.equal(form.presses(), 2);
  assert.ok(!form.hides());

  const quiet = asking();
  quiet.loads();
  quiet.wait(3100);
  assert.ok(!quiet.hides());
  quiet.comes();
  assert.equal(quiet.presses(), 0);
}

// What answers questions about cookies.
{
  const answers = ['guard.js', 'answer.js', 'store-cookie.js', 'store-item.js', 'when-there.js', 'choice.js', 'set-cookie.js', 'set-cookie-reload.js', 'set-local-storage-item.js', 'set-session-storage-item.js', 'trusted-set-cookie.js', 'trusted-set-cookie-reload.js', 'trusted-set-local-storage-item.js', 'trusted-set-session-storage-item.js', 'trusted-click-element.js', 'remove-class.js', 'set-attr.js', 'remove-cookie.js'];
  const site = (elements = {}, { cookies = {}, refused = false } = {}) => {
    const jar = new Map(Object.entries(cookies));
    const written = [], timers = [];
    let reloads = 0;
    const area = () => {
      const kept = new Map();
      return new Proxy({ getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v), removeItem: (k) => kept.delete(k) }, { ownKeys: () => [...kept.keys()], getOwnPropertyDescriptor: () => ({ enumerable: true, configurable: true }) });
    };
    const context = {
      location: { protocol: 'https:', hostname: 'www.shop.example', reload() { reloads++; } },
      localStorage: area(), sessionStorage: area(),
      CSS: { escape: (text) => text },
      MutationObserver: class { observe() {} disconnect() {} },
      setTimeout: (run) => { timers.push(run); return timers.length; },
      clearTimeout() {},
      addEventListener() {},
      document: {
        readyState: 'complete',
        addEventListener() {},
        querySelector: (selector) => elements[selector] ?? null,
        querySelectorAll: (selector) => (elements[selector] ? [elements[selector]] : []),
        get cookie() { return [...jar].map(([k, v]) => `${k}=${v}`).join('; '); },
        set cookie(text) {
          written.push(text);
          const [name, value] = text.split(';')[0].split('=');
          if (refused) return;
          if (/expires=Thu, 01 Jan 1970/.test(text)) jar.delete(name); else jar.set(name, value);
        },
      },
    };
    context.self = context.top = context;
    vm.createContext(context);
    vm.runInContext(answers.map(source).join('\n'), context);
    return { c: context, jar, written, reloads: () => reloads, run() { for (const one of timers.splice(0)) one(); } };
  };

  const plain = site();
  plain.c.zephiumSetCookie('choice', 'necessary');
  assert.equal(plain.written[0], 'choice=necessary; path=/; secure');
  plain.c.zephiumSetCookie('choice', 'necessary');
  assert.equal(plain.written.length, 1, 'what is there is not written again');
  for (const yes of ['accept', 'accepted', 'allow', 'granted', 'all', '40000', 'a=b']) plain.c.zephiumSetCookie('other', yes);
  plain.c.zephiumSetCookie('bad name', '1');
  assert.equal(plain.written.length, 1, 'only the fixed words');
  plain.c.zephiumSetLocalStorageItem('seen', 'true');
  plain.c.zephiumSetLocalStorageItem('asked', 'accepted');
  plain.c.zephiumSetSessionStorageItem('list', 'emptyArr');
  assert.equal(plain.c.localStorage.getItem('seen'), 'true');
  assert.equal(plain.c.localStorage.getItem('asked'), null);
  assert.equal(plain.c.sessionStorage.getItem('list'), '[]');
  plain.c.zephiumSetLocalStorageItem('seen', '$remove$');

  const again = site();
  again.c.zephiumSetCookieReload('choice', '0');
  again.c.zephiumSetCookieReload('choice', '0');
  assert.equal(again.reloads(), 1, 'once for one answer');
  const none = site({}, { refused: true });
  none.c.zephiumSetCookieReload('choice', '0');
  assert.equal(none.reloads(), 0, 'never in a circle where no cookie stays');

  const trusted = site();
  trusted.c.zephiumTrustedSetCookie('record', '{"a":false,"t":$now$}', '1year', '', 'domain', 'shop.example');
  assert.match(trusted.written[0], /^record=\{"a":false,"t":\d{13}\}; path=\/; max-age=31536000; domain=shop\.example; secure$/);
  trusted.c.zephiumTrustedSetLocalStorageItem('when', '$currentISODate$');
  assert.match(trusted.c.localStorage.getItem('when'), /^\d{4}-\d\d-\d\dT/);

  const pressed = [];
  const button = (text) => ({ textContent: text, getAttribute: () => null, click() { pressed.push(text); } });
  const asks = site({ '#more': button('Settings'), '#reject-all': button('Save'), '#b': button('Accept all'), '#c': button('Reject all'), 'x[a=","]': button('Refuse'), '#only-essential': button('Save'), '#n': button('Only necessary') });
  asks.c.zephiumTrustedClickElement('#c');
  asks.run(); asks.run();
  asks.c.zephiumTrustedClickElement('#b, #c');
  asks.run(); asks.run();
  asks.c.zephiumTrustedClickElement('#more, #c');
  asks.run(); asks.run();
  asks.c.zephiumTrustedClickElement('#reject-all');
  asks.run(); asks.run();
  asks.c.zephiumTrustedClickElement('x[a=","]');
  asks.run(); asks.run();
  for (const one of ['#only-essential', '#n']) {
    asks.c.zephiumTrustedClickElement(one);
    asks.run(); asks.run();
  }
  asks.c.zephiumTrustedClickElement('#c', 'cookie:answered');
  asks.c.zephiumTrustedClickElement('#missing');
  asks.run(); asks.run();
  assert.deepEqual(pressed, ['Reject all', 'Save', 'Refuse'], 'only what refuses');

  const names = new Set(['held', 'dark']);
  const attributes = new Map();
  const body = {
    localName: 'body',
    classList: { contains: (name) => names.has(name), remove: (...all) => all.forEach((name) => names.delete(name)) },
    getAttribute: (name) => attributes.get(name) ?? null,
    setAttribute: (name, value) => attributes.set(name, value),
  };
  const held = site({ '.held': body, body }, { cookies: { ask_me: '1', stay: '1' } });
  held.c.zephiumRemoveClass('held');
  assert.deepEqual([...names], ['dark']);
  held.c.zephiumSetAttr('body', 'data-open', 'false');
  held.c.zephiumSetAttr('body', 'onclick', '1');
  held.c.zephiumSetAttr('body', 'data-x', 'alert(1)');
  assert.deepEqual([...attributes], [['data-open', 'false']]);
  held.c.zephiumRemoveCookie('ask_');
  assert.deepEqual([...held.jar.keys()], ['stay']);

  // The same labels the agent's own reader is tried on.
  const reads = (words, wanted) => { for (const one of words) assert.equal(held.c.zephiumChoice(one), wanted, one); };
  reads(['Odrzuć wszystko', 'Alles ablehnen', 'Refuser les témoins', 'Rechazar todas', 'Отклонить все', 'すべて拒否', 'Reject all', 'Continue without accepting', 'Reject non-essential cookies', 'I do not agree', 'No, I do not agree', 'Disagree'], 'refuse');
  // A yes to something, and so never pressed.
  reads(['Only necessary', 'Kun nødvendige cookies', 'Nur notwendige Cookies akzeptieren', '必須のみ'], 'needed');
  reads(['Zaakceptuj wszystko', 'Allen zustimmen', 'Accepter les témoins', 'Hyväksy kaikki', 'すべて同意する', 'Accept', 'I agree', 'Yes'], 'accept');
  vm.runInContext(source('notice.js'), held.c);
  const refusesCookies = (name, label, before) => held.c.zephiumPlainRefusal(name, label, before);
  const uses = 'We use cookies to understand how you use this site.';
  for (const [name, label, before] of [
    ['cookie-banner', 'Decline', uses],
    ['onetrust-banner-sdk', 'Deny', 'We and our 812 partners store information on your device, such as cookies.'],
    ['', 'Reject all', 'Cookies and your privacy. Our partners and we personalise advertising.'],
    ['', 'Reject non-essential', 'This website uses cookies.'],
    ['message-button sp_choice_type_13', 'I do not agree', 'We and our 62 partners use cookies. Our privacy policy says more.'],
    ['cookie', 'Ablehnen', 'Wir verwenden Cookies und ähnliche Technologien.'],
    ['', 'Alle ablehnen', 'Datenschutz: Cookies helfen uns.'],
    ['', 'Tout refuser', 'Nos 120 partenaires et nous utilisons des cookies.'],
    ['', 'Rechazar todas', 'Utilizamos cookies propias y de terceros.'],
    ['', 'Rifiuta tutti', 'Utilizziamo i cookie per la pubblicità.'],
    ['', 'Alles weigeren', 'Wij gebruiken cookies en vragen je toestemming.'],
    ['', 'Recusar todos', 'Utilizamos cookies para publicidade.'],
    ['', 'Odrzuć wszystko', 'Używamy plików cookie, także w celach reklamowych.'],
    ['', 'Odmítnout vše', 'Používáme soubory cookie.'],
    ['', 'Avvisa alla', 'Vi använder cookies.'],
    ['', 'Avvis alle', 'Vi bruker informasjonskapsler.'],
    ['', 'Afvis alle', 'Vi bruger cookies.'],
    ['', 'Hylkää kaikki', 'Käytämme evästeitä mainontaan.'],
    ['cookie-notice', 'Elutasítom', 'Az oldal sütiket használ: hirdetések.'],
    ['', 'Respinge tot', 'Folosim cookie-uri.'],
    ['', 'Tümünü reddet', 'Çerezleri reklam için kullanıyoruz.'],
    ['', 'Απόρριψη όλων', 'Χρησιμοποιούμε cookies.'],
    ['', 'Отклонить все', 'Мы используем файлы cookie.'],
    ['', 'Відхилити всі', 'Ми використовуємо файли cookie.'],
    ['', 'すべて拒否', '当サイトはクッキーを使用します。'],
    ['', '全部拒绝', '我们使用 Cookie 分析流量。'],
    ['', '모두 거부', '쿠키를 사용합니다.'],
  ]) assert.ok(refusesCookies(name, label, before), `${label}: ${before}`);
  const baking = 'Cookie baking on Friday. 5 pm, in the kitchen. Ann invites you and 4 others.';
  for (const [name, label, before] of [
    ['', 'Decline', baking],
    ['', 'Decline all', baking],
    ['message-button', 'I do not agree', uses],
    ['Cookie baking on Friday', 'Decline', baking],
    ['', 'Decline', `${uses} Ann wants to be your friend.`],
    ['', 'Decline invitation', `${uses} Ann invites you.`],
    ['cookie-order', 'Reject', 'Order 1204: 200 personalised cookies for the cafe, our partner since 2019. Tracking number 88.'],
    ['cookie-order', 'Reject all', '3 orders of cookies wait. We use butter in our cookies.'],
    ['cookie-order', 'Decline order', `${uses} Order 1204.`],
    ['', 'Nein, ablehnen', 'Einladung zum Cookies backen am Freitag.'],
    ['consent-form', 'Decline', 'Consent to the trip on Friday.'],
    ['', 'Reject all', 'Changes to this document: 4 suggestions.'],
  ]) assert.ok(!refusesCookies(name, label, before), `${label}: ${before}`);
  assert.ok(!held.c.zephiumNoticeProduct('cmp-dialog cmp-menu trusted-list'));
  assert.ok(held.c.zephiumNoticeProduct('truste_overlay'));
  reads(['Settings', 'Mehr Informationen', 'Close', 'OK', 'Continue', ''], null);
}

console.log('scriptlet library: all checks passed');
