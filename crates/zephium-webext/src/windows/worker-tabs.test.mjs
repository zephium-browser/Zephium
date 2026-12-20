import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./worker-tabs.js', import.meta.url), 'utf8');
const settle = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
};
const HOST = 'chrome-extension://fixture/zephium-windows-host/host.html';

function event() {
  const listeners = new Set();
  return {
    addListener: listener => { listeners.add(listener); },
    removeListener: listener => { listeners.delete(listener); },
    hasListener: listener => listeners.has(listener),
    emit: (...args) => { for (const listener of [...listeners]) listener(...args); }
  };
}

function fixture() {
  const state = {
    queryResult: [{id: 41, url: 'https://example.test/'}],
    queryCalls: [],
    sendCalls: [],
    pullResponse: null,
    onSend: null,
    pageLanguage: 'fr',
    executeCalls: [],
    nativeDetectCalls: 0,
    nativeDetectMode: 'hang',
    nativeDetectLanguage: 'de',
    detectResult: undefined
  };
  const onMessage = event();
  const onRemoved = event();
  const timers = new Map();
  let nextTimer = 1;
  const runtime = {
    id: 'fixture',
    getURL: path => `chrome-extension://fixture/${String(path).replace(/^\/+/, '')}`,
    onMessage,
    sendMessage: message => {
      state.sendCalls.push(message);
      if (state.onSend) return state.onSend(message);
      return Promise.resolve(state.pullResponse);
    }
  };
  const tabs = {
    query: function (...args) {
      state.queryCalls.push(args);
      if (typeof args[1] === 'function') { args[1](state.queryResult); return undefined; }
      return Promise.resolve(state.queryResult);
    },
    detectLanguage: function (...args) {
      state.nativeDetectCalls++;
      if (state.nativeDetectMode === 'hang') return undefined;
      const callback = typeof args[0] === 'function' ? args[0] : args[1];
      callback(state.nativeDetectLanguage);
      return undefined;
    },
    onRemoved
  };
  const scripting = {
    executeScript: async options => {
      state.executeCalls.push(options);
      return [{result: state.pageLanguage}];
    }
  };
  const i18n = {detectLanguage: (text, callback) => callback({isReliable: true, languages: [{language: 'fr'}]})};
  const chrome = {runtime, tabs, scripting, i18n};
  const context = {
    chrome,
    setTimeout: (fn, ms) => { const id = nextTimer++; timers.set(id, {fn, ms}); return id; },
    clearTimeout: id => { timers.delete(id); },
    Promise, Map, Object, Number, String, Array, Error
  };
  vm.runInNewContext(source, context);
  const runTimer = ms => {
    for (const [id, timer] of [...timers]) {
      if (timer.ms === ms) { timers.delete(id); timer.fn(); }
    }
  };
  const push = (value, sender = {id: 'fixture', url: HOST}) => {
    onMessage.emit({__zephiumActiveTab: value}, sender);
  };
  return {state, chrome, runtime, tabs, onMessage, onRemoved, push, runTimer, timers};
}

for (const [name, shape] of [
  ['lastFocusedNormal', {active: true, lastFocusedWindow: true, windowType: 'normal'}],
  ['lastFocusedApp', {active: true, lastFocusedWindow: true, windowType: 'app'}],
  ['normal', {active: true, windowType: 'normal'}],
  ['currentWindow', {active: true, currentWindow: true}]
]) {
  test(`pushed binding rewrites ${name} query without mutating it`, async () => {
    const {state, tabs, push} = fixture();
    push({windowId: 77, tabId: 41});
    const query = {...shape, url: 'https://*/*'};
    const before = structuredClone(query);
    const result = await tabs.query(query);
    assert.deepEqual(result, state.queryResult);
    const passed = state.queryCalls[0][0];
    assert.notEqual(passed, query);
    assert.deepEqual(query, before);
    assert.equal(passed.windowId, 77);
    assert.equal(passed.active, true);
    assert.equal(passed.url, 'https://*/*');
    for (const key of ['currentWindow', 'lastFocusedWindow', 'windowType']) {
      assert.equal(key in passed, false);
    }
    // Callback style is preserved and receives the same native result.
    let replied;
    tabs.query({...shape}, value => { replied = value; });
    assert.deepEqual(replied, state.queryResult);
    assert.equal(state.queryCalls[1][0].windowId, 77);
    assert.equal(typeof state.queryCalls[1][1], 'function');
  });
}

test('explicit windowId, non-active, and empty queries pass through with host hidden', async () => {
  const {state, tabs, push} = fixture();
  push({windowId: 77, tabId: 41});
  const explicit = {active: true, windowId: 9, currentWindow: true};
  await tabs.query(explicit);
  assert.equal(state.queryCalls[0][0], explicit);
  const inactive = {active: false, windowType: 'normal'};
  await tabs.query(inactive);
  assert.equal(state.queryCalls[1][0], inactive);
  state.queryResult = [
    {id: 1, url: 'https://example.test/'},
    {id: 2, url: 'chrome-extension://fixture/zephium-windows-host/host.html'}
  ];
  const all = await tabs.query({});
  assert.deepEqual(all, [{id: 1, url: 'https://example.test/'}]);
  let callbackResult;
  tabs.query({}, value => { callbackResult = value; });
  assert.deepEqual(callbackResult, [{id: 1, url: 'https://example.test/'}]);
});

test('internal control messages do not leak to extension onMessage listeners', () => {
  const {state, runtime, onMessage, push} = fixture();
  const seen = [];
  const extensionListener = (message, sender, reply) => {
    seen.push(message);
    if (reply) reply('extension');
    return false;
  };
  runtime.onMessage.addListener(extensionListener);
  assert.equal(runtime.onMessage.hasListener(extensionListener), true);
  push({windowId: 77, tabId: 41});
  onMessage.emit({__zephiumGetActiveTab: true}, {id: 'fixture', url: HOST});
  assert.deepEqual(seen, []);
  onMessage.emit({hello: 'world'}, {id: 'fixture', url: HOST});
  assert.deepEqual(seen, [{hello: 'world'}]);
  runtime.onMessage.removeListener(extensionListener);
  assert.equal(runtime.onMessage.hasListener(extensionListener), false);
  onMessage.emit({second: true}, {id: 'fixture', url: HOST});
  assert.deepEqual(seen, [{hello: 'world'}]);
  assert.equal(state.sendCalls.length, 0);
});

test('foreign or malformed pushes cannot set the binding', async () => {
  const {state, tabs, push} = fixture();
  state.pullResponse = {windowId: 88, tabId: 52};
  push({windowId: 77, tabId: 41}, {id: 'other', url: HOST});
  push({windowId: 77, tabId: 41}, {id: 'fixture', url: 'chrome-extension://fixture/other.html'});
  push({windowId: 77, tabId: '41'});
  await tabs.query({active: true, lastFocusedWindow: true});
  assert.equal(state.sendCalls.length, 1);
  assert.equal(state.sendCalls[0].__zephiumGetActiveTab, true);
  assert.equal(state.queryCalls[0][0].windowId, 88);
});

test('cold wake pulls the binding with a bounded fallback to the native query', async () => {
  const {state, tabs} = fixture();
  state.pullResponse = {windowId: 88, tabId: 52};
  const result = await tabs.query({active: true, lastFocusedWindow: true, windowType: 'normal'});
  assert.deepEqual(result, state.queryResult);
  assert.equal(state.sendCalls.length, 1);
  assert.equal(state.sendCalls[0].__zephiumGetActiveTab, true);
  assert.equal(state.queryCalls[0][0].windowId, 88);
  assert.equal('lastFocusedWindow' in state.queryCalls[0][0], false);
  assert.equal('windowType' in state.queryCalls[0][0], false);

  const second = fixture();
  second.state.onSend = () => new Promise(() => {});
  let resolved;
  const pending = second.tabs.query({active: true, currentWindow: true});
  pending.then(value => { resolved = value; });
  await settle();
  assert.equal(second.state.queryCalls.length, 0);
  second.runTimer(500);
  await settle();
  assert.deepEqual(resolved, second.state.queryResult);
  assert.equal(second.state.queryCalls.length, 1);
  assert.equal(second.state.queryCalls[0][0].windowId, undefined);
  assert.equal(second.state.queryCalls[0][0].currentWindow, true);

  // Callback style also waits for the bounded pull before querying.
  const third = fixture();
  third.state.pullResponse = {windowId: 91, tabId: 61};
  let callbackResult;
  const returned = third.tabs.query({active: true, lastFocusedWindow: true}, value => { callbackResult = value; });
  assert.equal(returned, undefined);
  await settle();
  assert.deepEqual(callbackResult, third.state.queryResult);
  assert.equal(third.state.queryCalls[0][0].windowId, 91);
});

test('cleared binding and removed tabs stop rewriting active queries', async () => {
  const {state, tabs, push, onRemoved} = fixture();
  push({windowId: 77, tabId: 41});
  push(null);
  state.pullResponse = null;
  await tabs.query({active: true, lastFocusedWindow: true});
  assert.equal(state.sendCalls.length, 1);
  assert.equal(state.sendCalls[0].__zephiumGetActiveTab, true);
  assert.equal(state.queryCalls[0][0].windowId, undefined);
  assert.equal(state.queryCalls[0][0].lastFocusedWindow, true);

  const second = fixture();
  second.push({windowId: 77, tabId: 41});
  second.onRemoved.emit(41);
  second.state.pullResponse = null;
  await second.tabs.query({active: true, windowType: 'normal'});
  assert.equal(second.state.queryCalls[0][0].windowId, undefined);
  assert.equal(second.state.queryCalls[0][0].windowType, 'normal');
});

test('detectLanguage falls back to page i18n detection when native never answers', async () => {
  const {state, tabs, push, runTimer} = fixture();
  push({windowId: 77, tabId: 41});
  let replied;
  tabs.detectLanguage(41, language => { replied = language; });
  await settle();
  assert.equal(replied, undefined);
  runTimer(400);
  await settle();
  assert.equal(replied, 'fr');
  assert.equal(state.executeCalls.length, 1);
  assert.equal(state.executeCalls[0].target.tabId, 41);
  assert.equal(state.executeCalls[0].target.frameIds.length, 1);
  assert.equal(state.executeCalls[0].target.frameIds[0], 0);

  let noArgReply;
  tabs.detectLanguage(language => { noArgReply = language; });
  await settle();
  runTimer(400);
  await settle();
  assert.equal(noArgReply, 'fr');
  assert.equal(state.executeCalls[1].target.tabId, 41);

  state.pageLanguage = 'es';
  const promise = tabs.detectLanguage(41);
  await settle();
  runTimer(400);
  await settle();
  assert.equal(await promise, 'es');
});

test('detectLanguage preserves a native callback and its immediate result', async () => {
  const {state, tabs, timers} = fixture();
  state.nativeDetectMode = 'callback';
  state.nativeDetectLanguage = 'de';
  let replied;
  tabs.detectLanguage(41, language => { replied = language; });
  assert.equal(replied, 'de');
  assert.equal(state.executeCalls.length, 0);
  assert.equal(timers.size, 0);
});
