import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./worker-compat.js', import.meta.url), 'utf8');
function event() {
  const listeners = new Set();
  return {listeners, addListener: fn => listeners.add(fn), removeListener: fn => listeners.delete(fn),
    emit: (...args) => [...listeners].map(fn => fn(...args))};
}
const rescueQuery = {value: async () => []};
function fixture(sendMessage, withoutGroups = false, debuggerApi) {
  const calls = [], timers = new Set();
  rescueQuery.value = async () => [{id: 42, windowId: 7, url: 'https://example.com/', active: true}, {id: 99, windowId: 7, url: 'https://example.com/'}];
  const chrome = {
    debugger: debuggerApi,
    runtime: {sendMessage, getManifest: () => ({permissions: ['tabs', 'tabGroups']}), id: 'a'.repeat(32), onMessage: event(), getURL: path => `chrome-extension://${'a'.repeat(32)}/${path.replace(/^\/+/, '')}`},
    tabs: {onCreated: event(), onRemoved: event(), onUpdated: event(), create: (properties, callback) => calls.push({properties, callback}),
      get: (id, cb) => {
        const tab = {id, windowId: 7, url: 'https://example.com/'};
        return cb ? cb(tab) : Promise.resolve(tab);
      },
      group: async () => 1,
      ungroup: async () => {},
      update: async () => {},
      remove: async () => {},
      query: (options, cb) => {
        const result = rescueQuery.value(options);
        if (cb) result.then(cb);
        else return result;
      }},
    tabGroups: {
      get: async () => { throw new Error('No tab group with id: 1.'); },
      query: async () => [],
      update: async () => ({}),
      remove: async () => {},
    },
    windows: {
      create: (properties, callback) => { calls.push({properties, callback}); },
      getLastFocused: (options, callback) => callback?.(undefined)
    },
    action: {onClicked: event(), isEnabled: async () => true, getPopup: async () => ''}
  };
  if (withoutGroups) delete chrome.tabGroups;
  const context = vm.createContext({chrome, URL, setTimeout: (fn, ms) => {
    if (ms === 150) return setTimeout(fn, ms);
    timers.add(fn);
    return fn;
  }, clearTimeout: fn => { if (!timers.delete(fn)) clearTimeout(fn); }});
  vm.runInContext(source, context);
  return {chrome, calls, timers, context};
}

test('create and the action relay keep working after the worker replaces its chrome global', async () => {
  // Proton Pass swaps `chrome` for a locked Proxy once its worker starts.
  const {chrome, calls, context} = fixture();
  const {runtime} = chrome;
  context.chrome = new Proxy({}, {get: () => undefined});
  const result = chrome.tabs.create({url: 'https://example.com/'});
  calls[0].callback({id: 7});
  assert.equal((await result).id, 7);
  const host = {id: runtime.id, url: runtime.getURL('zephium-windows-host/host.html')};
  const seen = [];
  chrome.action.onClicked.addListener(tab => seen.push(tab.id));
  const reply = await new Promise(resolve => runtime.onMessage.emit({__zephiumActionClick: true, tabId: 5}, host, resolve));
  assert.equal(reply.dispatched, true);
  assert.deepEqual(seen, [5]);
});

test('native Tab result wins and the temporary listener is removed', async () => {
  const {chrome, calls, timers} = fixture();
  const result = chrome.tabs.create({url: 'https://example.com/'});
  calls[0].callback({id: 7});
  assert.equal((await result).id, 7);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
  assert.equal(timers.size, 0);
});

test('concurrent same-URL creates settle FIFO in promise and callback forms', async () => {
  const {chrome, calls} = fixture();
  const first = chrome.tabs.create({url: 'https://example.com/'});
  let callbackTab;
  assert.equal(chrome.tabs.create({url: 'https://example.com/'}, tab => callbackTab = tab), undefined);
  chrome.tabs.onCreated.emit({id: 11});
  calls[0].callback(undefined);
  calls[1].callback(undefined);
  chrome.tabs.onCreated.emit({id: 12});
  assert.equal((await first).id, 11);
  await Promise.resolve();
  assert.equal(callbackTab.id, 12);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('a user-created tab is ignored and different URLs settle out of order', async () => {
  const {chrome, calls, timers} = fixture();
  const first = chrome.tabs.create({url: 'https://EXAMPLE.com:443'});
  let callbackTab;
  chrome.tabs.create({url: 'https://example.org/login'}, tab => callbackTab = tab);
  calls.forEach(call => call.callback());
  chrome.tabs.onCreated.emit({id: 90, url: 'https://unrelated.example/'});
  await Promise.resolve();
  assert.equal(callbackTab, undefined);
  assert.equal(timers.size, 2);
  chrome.tabs.onCreated.emit({id: 12, pendingUrl: 'https://example.org/login', url: 'about:blank'});
  chrome.tabs.onCreated.emit({id: 11, url: 'https://example.com/'});
  assert.equal((await first).id, 11);
  assert.equal(callbackTab.id, 12);
  assert.equal(timers.size, 0);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('relative extension URLs match native absolute URLs before FIFO', async () => {
  const {chrome, calls} = fixture();
  const first = chrome.tabs.create({url: 'first.html'});
  const second = chrome.tabs.create({url: 'second.html'});
  calls.forEach(call => call.callback());
  chrome.tabs.onCreated.emit({id: 22, url: chrome.runtime.getURL('second.html')});
  chrome.tabs.onCreated.emit({id: 21, url: chrome.runtime.getURL('first.html')});
  assert.equal((await first).id, 21);
  assert.equal((await second).id, 22);
});

test('native errors reject promises and expose callback lastError only during callback', async () => {
  const {chrome, calls} = fixture();
  const first = chrome.tabs.create({url: 'invalid'});
  chrome.runtime.lastError = {message: 'Native rejection'};
  calls[0].callback();
  delete chrome.runtime.lastError;
  await assert.rejects(first, /Native rejection/);
  let message;
  chrome.tabs.create({url: 'invalid'}, () => message = chrome.runtime.lastError?.message);
  chrome.runtime.lastError = {message: 'Callback rejection'};
  calls[1].callback();
  delete chrome.runtime.lastError;
  await Promise.resolve();
  assert.equal(message, 'Callback rejection');
  assert.equal(chrome.runtime.lastError, undefined);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('a denied create with no native event times out without leaking listeners', async () => {
  const {chrome, calls, timers} = fixture();
  rescueQuery.value = async () => [];
  const result = chrome.tabs.create({url: 'https://example.com/'});
  calls[0].callback();
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  await assert.rejects(result, /timed out/);
  assert.equal(timers.size, 0);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('tabs.create rescues from tabs.query when neither callback nor event fires', async () => {
  const {chrome, calls, timers} = fixture();
  const result = chrome.tabs.create({url: 'https://example.org/rescue'});
  calls[0].callback();
  // The tab exists in the live list but no onCreated reached this worker.
  rescueQuery.value = async () => [{id: 88, windowId: 7, url: 'https://example.org/rescue'}];
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  const tab = await result;
  assert.equal(tab.id, 88);
  assert.equal(timers.size, 0);
});

test('action relay checks host identity and honors listener removal and popup changes', async () => {
  const {chrome} = fixture();
  const seen = [];
  const removed = () => assert.fail('removed listener called');
  chrome.action.onClicked.addListener(removed);
  chrome.action.onClicked.removeListener(removed);
  chrome.action.onClicked.addListener(tab => seen.push(tab.id));
  const host = {id: chrome.runtime.id, url: chrome.runtime.getURL('zephium-windows-host/host.html')};
  const message = {__zephiumActionClick: true, tabId: 23};
  chrome.runtime.onMessage.emit(message, {...host, url: 'https://example.com/'}, () => assert.fail('web sender accepted'));
  const dispatch = () => new Promise(resolve => chrome.runtime.onMessage.emit(message, host, resolve));
  assert.equal((await dispatch()).dispatched, true);
  assert.deepEqual(seen, [23]);
  chrome.action.getPopup = async () => chrome.runtime.getURL('popup.html');
  assert.match((await dispatch()).error, /Action changed/);
  assert.deepEqual(seen, [23]);
});

test('windows.create returns a window with tabs when the native result is empty', async () => {
  const {chrome, calls} = fixture();
  const result = chrome.windows.create({url: 'https://example.com/'});
  // Native windows.create callback resolves without a window object (WebView2).
  calls[0].callback(undefined);
  chrome.tabs.onCreated.emit({id: 42, windowId: 7, url: 'https://example.com/'});
  const win = await result;
  assert.equal(win.id, 7);
  assert.equal(win.tabs[0].id, 42);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('tabs.create settles from onCreated when the native callback never fires', async () => {
  const {chrome, calls} = fixture();
  const result = chrome.tabs.create({url: 'https://example.com/'});
  // WebView2: callback never fires, but onCreated does.
  chrome.tabs.onCreated.emit({id: 99, windowId: 7, url: 'https://example.com/'});
  const tab = await result;
  assert.equal(tab.id, 99);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('tabGroups mirror groups extension-created tabs and stamps groupId', async () => {
  const {chrome, calls} = fixture();
  const result = chrome.tabs.create({url: 'https://example.com/'});
  chrome.tabs.onCreated.emit({id: 99, windowId: 7, url: 'https://example.com/'});
  await result;
  const gid = await chrome.tabs.group({tabIds: [99], createProperties: {windowId: 7}});
  assert.equal(typeof gid, 'number');
  const updated = await chrome.tabGroups.update(gid, {title: 'Alma', color: 'grey'});
  assert.equal(updated.title, 'Alma');
  const found = await chrome.tabGroups.query({windowId: 7});
  assert.deepEqual([...found].map(g => g.title), ['Alma']);
  const fetched = await chrome.tabGroups.get(gid);
  assert.equal(fetched.id, gid);
  const tab = await chrome.tabs.get(99);
  assert.equal(tab.groupId, gid, 'tabs.get stamps groupId');
  const listed = await chrome.tabs.query({windowId: 7});
  const grouped = [...listed].find(t => t.id === 99);
  assert.equal(grouped?.groupId, gid);
  await chrome.tabs.ungroup({tabIds: [99]});
  const after = await chrome.tabs.get(99);
  assert.equal(after.groupId, undefined);
});

test('tabs.create settles from an about:blank onCreated event when the native callback never fires', async () => {
  const {chrome} = fixture();
  const result = chrome.tabs.create({url: 'https://example.com/'});
  // WebView2: callback never fires; the tab is born on about:blank and its
  // real URL arrives later, with no event the shim can track.
  chrome.tabs.onCreated.emit({id: 77, windowId: 7, url: 'about:blank'});
  const tab = await result;
  assert.equal(tab.id, 77);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1); // permanent recorder stays
});

test('a user-created tab is never captured into an extension group', async () => {
  const {chrome} = fixture();
  // No pending tabs.create: an onCreated from the user must not group.
  chrome.tabs.onCreated.emit({id: 55, windowId: 7, url: 'https://example.com/'});
  const tab = await chrome.tabs.get(55);
  assert.equal(tab.groupId, undefined);
  assert.deepEqual([...await chrome.tabGroups.query({})], []);
});

test('tabs.group mirror installs when WebView2 exposes no native group', async () => {
  // Fresh fixture whose tabs has no group at all, like WebView2.
  const idle = async () => {};
  const chrome2 = {
    runtime: {id: 'a'.repeat(32), onMessage: event(), getURL: path => `chrome-extension://${'a'.repeat(32)}/${path.replace(/^\/+/, '')}`},
    tabs: {onCreated: event(), create: (properties, callback) => {},
      get: async id => ({id, windowId: 7, url: 'https://example.com/'}),
      ungroup: idle, remove: idle,
      query: async () => [{id: 99, windowId: 7, url: 'https://example.com/'}]},
    tabGroups: {
      get: async () => { throw new Error('No tab group with id: 1.'); },
      query: async () => [], update: async () => ({}), remove: idle,
    },
    windows: {
      create: (properties, callback) => {},
      getLastFocused: (options, callback) => callback?.(undefined)
    },
    action: {onClicked: event(), isEnabled: async () => true, getPopup: async () => ''}
  };
  const timers2 = new Set();
  const context2 = vm.createContext({chrome: chrome2, URL, setTimeout: fn => { timers2.add(fn); return fn; }, clearTimeout: fn => timers2.delete(fn)});
  vm.runInContext(source, context2);
  assert.equal(typeof chrome2.tabs.group, 'function');
  const gid = await chrome2.tabs.group({tabIds: 99});
  assert.equal((await chrome2.tabGroups.query({windowId: 7}))[0]?.id, gid);
  assert.equal(typeof gid, 'number');
  const tab = await chrome2.tabs.get(99);
  assert.equal(tab.groupId, gid);
  await chrome2.tabs.remove(99);
  assert.equal((await chrome2.tabs.get(99)).groupId, undefined);
});

test('windows.getLastFocused synthesizes a window from the active tab', async () => {
  const {chrome} = fixture();
  const win = await chrome.windows.getLastFocused({windowTypes: ['normal']});
  assert.equal(win.id, 7);
  assert.equal(win.tabs[0].id, 42);
  assert.equal(win.focused, true);
});

test('background creation uses only a new controller in the acknowledged window', async () => {
  const ops = [];
  const {chrome, calls} = fixture(async msg => {
    ops.push([msg.op, msg.owner]);
    return {windowId: 9, owner: 34};
  });
  const old = {id: 1, windowId: 7, url: 'https://example.com/'};
  const tab = {id: 42, windowId: 9, url: 'about:blank'};
  rescueQuery.value = async () => ops.length ? [old, tab, {...old, id: 8}] : [old];
  assert.equal((await chrome.tabs.create({active: false, url: old.url, windowId: 7})).id, 42);
  await chrome.tabs.update(42, {url: old.url});
  await chrome.tabs.remove(42);
  assert.deepEqual(ops, [['create', undefined], ['navigate', 34], ['close', 34]]);
  assert.equal(calls.length, 0);
});

test('a refused Shell creation cannot claim a user tab or retry native create', async () => {
  const {chrome, calls} = fixture(async () => null);
  await assert.rejects(chrome.tabs.create({active: false}), /denied/);
  assert.equal(calls.length, 0);
});

test('a worker with tabGroups permission can label its created tab without a native groups namespace', async () => {
  const {chrome} = fixture(async () => ({windowId: 9, owner: 34}), true);
  let queries = 0;
  rescueQuery.value = async () => queries++ ? [{id: 42, windowId: 9}] : [];
  const tab = await chrome.tabs.create({active: false});
  const group = await chrome.tabs.group({tabIds: [tab.id], createProperties: {windowId: 9}});
  await chrome.tabGroups.update(group, {title: 'Alma'});
  assert.equal((await chrome.tabGroups.get((await chrome.tabs.get(tab.id)).groupId)).title, 'Alma');
});

test('a prewarmed controller retains its native tab id across Shell adoption', async () => {
  const {chrome} = fixture(async () => ({windowId: 9, owner: 34, adoptedSpare: true}));
  const spare = {id: 42, windowId: 9, url: 'about:blank'};
  rescueQuery.value = async () => [{...spare, id: 1, windowId: 7}, spare];
  const tab = await chrome.tabs.create({active: false, url: 'https://example.com/'});
  assert.equal(tab.id, 42);
});

test('pre-existing ids require confirmed adoption and a stable unique window', async () => {
  for (const [adoptedSpare, priorWindow, count] of [[false, 9, 1], [true, 8, 1], [true, 9, 2]]) {
    const ops = [];
    const {chrome, context} = fixture(async msg => {
      ops.push(msg.op);
      return {windowId: 9, owner: 34, adoptedSpare};
    });
    context.setTimeout = fn => queueMicrotask(fn);
    rescueQuery.value = async () => Array.from({length: count}, (_, id) =>
      ({id, windowId: ops.length ? 9 : priorWindow, url: 'about:blank'}));
    await assert.rejects(chrome.tabs.create({active: false}), /missing from native/);
    assert.deepEqual(ops, ['create', 'close']);
  }
});

test('completed groups only contain explicitly requested tabs', async () => {
  const {chrome} = fixture();
  const gid = await chrome.tabs.group({tabIds: 42});
  const created = chrome.tabs.create({url: 'https://example.com/'});
  chrome.tabs.onCreated.emit({id: 99, windowId: 7});
  assert.equal((await created).groupId, undefined);
  await chrome.tabGroups.update(gid, {collapsed: true});
  assert.equal((await chrome.tabGroups.get(gid)).collapsed, true);
});

test('group metadata reaches callbacks and clears for scalar and array ungroup', async () => {
  const {chrome} = fixture();
  const gid = await chrome.tabs.group({tabIds: [42, 99]});
  const tab = await new Promise(resolve => chrome.tabs.get(42, resolve));
  const list = await new Promise(resolve => chrome.tabs.query({}, resolve));
  assert.equal(tab.groupId, gid);
  assert.deepEqual(list.map(t => t.groupId), [gid, gid]);
  await chrome.tabs.ungroup(42);
  await chrome.tabs.ungroup([99]);
  assert.deepEqual((await chrome.tabs.query({})).map(t => t.groupId), [undefined, undefined]);
});

test('a timed out create cannot reuse a previous result or a different URL', async () => {
  const {chrome, calls, timers} = fixture();
  const url = 'https://example.com/';
  const first = chrome.tabs.create({url});
  calls[0].callback({id: 42, url});
  await first;
  rescueQuery.value = async () => [{id: 42, url}, {id: 99, url: 'https://other.example/'}];
  const second = chrome.tabs.create({url});
  calls[1].callback();
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  await assert.rejects(second, /timed out/);
});

test('native window errors reject and detach the listener', async () => {
  const {chrome, calls} = fixture();
  const result = chrome.windows.create({});
  chrome.runtime.lastError = {message: 'Window denied'};
  calls[0].callback();
  delete chrome.runtime.lastError;
  await assert.rejects(result, /Window denied/);
  assert.equal(chrome.tabs.onCreated.listeners.size, 1);
});

test('getLastFocused accepts just a callback', async () => {
  const {chrome} = fixture();
  const win = await new Promise(resolve => {
    assert.equal(chrome.windows.getLastFocused(resolve), undefined);
  });
  assert.equal(win.id, 7);
});

test('two pending creates cannot both rescue the same tab', async () => {
  const {chrome, timers} = fixture();
  const url = 'https://example.org/shared';
  const first = chrome.tabs.create({url});
  const second = chrome.tabs.create({url});
  rescueQuery.value = async () => [{id: 88, windowId: 7, url}];
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  const outcomes = await Promise.allSettled([first, second]);
  assert.equal(outcomes[0].value.id, 88);
  assert.match(outcomes[1].reason.message, /timed out/);
});

test('a debugger target identifies the controller without a window hint', async () => {
  const ops = [];
  const {chrome} = fixture(async msg => {
    ops.push(msg.op);
    return {target: 'T', owner: 34};
  }, false, {getTargets: async () => [{id: 'T', tabId: 42}]});
  rescueQuery.value = async () => [];
  const tab = await chrome.tabs.create({active: false});
  assert.equal(tab.id, 42);
  assert.deepEqual(ops, ['create']);
});

test('a missing window reply cannot claim existing tabs even at the requested URL', async () => {
  for (const url of ['https://example.com/', 'https://other.example/']) {
    const {chrome, calls, timers} = fixture();
    const result = chrome.windows.create({url});
    calls[0].callback();
    await new Promise(resolve => setImmediate(resolve));
    for (const timer of [...timers]) timer();
    await assert.rejects(result, /timed out/);
    assert.equal(chrome.tabs.onCreated.listeners.size, 1);
  }
});

test('the native window id takes precedence over unrelated creation events', async () => {
  const {chrome, calls} = fixture();
  const result = chrome.windows.create({});
  chrome.tabs.onCreated.emit({id: 50, windowId: 8});
  calls[0].callback({id: 7});
  const win = await result;
  assert.deepEqual(Array.from(win.tabs, t => t.id), [42, 99]);
});

test('bulk removal stays within the eight pending host replies', async () => {
  const live = [], closed = [];
  let pending = 0;
  const {chrome} = fixture(async msg => {
    if (msg.op === 'create') {
      const id = live.length + 1;
      live.push({id, windowId: id});
      return {windowId: id, owner: id};
    }
    assert.equal(msg.op, 'close');
    assert.ok(++pending <= 8);
    await Promise.resolve();
    closed.push(msg.owner);
    pending--;
    return {};
  });
  rescueQuery.value = async () => live;
  for (let i = 0; i < 10; i++) await chrome.tabs.create({active: false});
  const ids = live.map(tab => tab.id);
  await chrome.tabs.remove(ids);
  assert.deepEqual(closed, ids);
});

test('window recovery follows only a newly created blank tab to the requested URL', async () => {
  const {chrome, calls, timers} = fixture();
  const url = 'https://wanted.example/';
  const result = chrome.windows.create({url});
  calls[0].callback();
  chrome.tabs.onCreated.emit({id: 81, windowId: 8, url: 'about:blank'});
  chrome.tabs.onUpdated.emit(42, {url}, {id: 42, windowId: 7, url});
  chrome.tabs.onUpdated.emit(81, {url}, {id: 81, windowId: 8, url});
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  assert.equal((await result).id, 8);
  assert.equal(chrome.tabs.onUpdated.listeners.size, 0);
});

test('an unrelated blank tab cannot beat the requested foreground tab', async () => {
  const {chrome} = fixture();
  const url = 'https://wanted.example/';
  const result = chrome.tabs.create({active: true, url});
  chrome.tabs.onCreated.emit({id: 77, windowId: 7, url: 'about:blank'});
  await new Promise(resolve => setImmediate(resolve));
  chrome.tabs.onCreated.emit({id: 88, windowId: 7, url});
  assert.equal((await result).id, 88);
});

test('a pending foreground navigation can finish from a later URL update', async () => {
  const {chrome} = fixture();
  const url = 'https://wanted.example/';
  const blank = {id: 77, windowId: 7, url: 'about:blank'};
  chrome.tabs.get = async () => blank;
  const result = chrome.tabs.create({active: true, url});
  chrome.tabs.onCreated.emit(blank);
  await new Promise(resolve => setImmediate(resolve));
  chrome.tabs.onUpdated.emit(77, {url}, {...blank, url});
  assert.equal((await result).url, url);
  assert.equal(chrome.tabs.onUpdated.listeners.size, 0);
});

test('windows.create accepts just a callback', async () => {
  const {chrome, calls} = fixture();
  const result = new Promise(resolve => {
    assert.equal(chrome.windows.create(resolve), undefined);
  });
  calls[0].callback({id: 7});
  assert.equal((await result).id, 7);
});

test('window creation reads errors from the original runtime after chrome replacement', async () => {
  const {chrome, context, calls} = fixture();
  context.chrome = {};
  const result = chrome.windows.create({});
  chrome.runtime.lastError = {message: 'Denied'};
  calls[0].callback({id: 7});
  delete chrome.runtime.lastError;
  await assert.rejects(result, /Denied/);
});

test('getLastFocused reports native failures instead of returning another window', async () => {
  const {chrome} = fixture();
  chrome.runtime.lastError = {message: 'No access'};
  const result = chrome.windows.getLastFocused();
  delete chrome.runtime.lastError;
  await assert.rejects(result, /No access/);
});

test('a native reply retires its blank tab before a concurrent URL update', async () => {
  const {chrome, calls} = fixture();
  const url = 'https://wanted.example/';
  const first = chrome.tabs.create({url});
  const second = chrome.tabs.create({url});
  chrome.tabs.onCreated.emit({id: 77, url: 'about:blank'});
  calls[0].callback({id: 77, url});
  chrome.tabs.onUpdated.emit(77, {url}, {id: 77, url});
  calls[1].callback({id: 88, url});
  assert.equal((await first).id, 77);
  assert.equal((await second).id, 88);
});

test('a native tab id takes priority over a same-URL creation event', async () => {
  const {chrome, calls} = fixture();
  const url = 'https://example.com/';
  const result = chrome.tabs.create({url});
  chrome.tabs.onCreated.emit({id: 90, url});
  await new Promise(resolve => setImmediate(resolve));
  calls[0].callback({id: 77, url});
  assert.equal((await result).id, 77);
});

test('multiple same-URL events without a native reply are ambiguous', async () => {
  const {chrome} = fixture();
  const url = 'https://example.com/';
  const result = chrome.tabs.create({url});
  chrome.tabs.onCreated.emit({id: 90, url});
  chrome.tabs.onCreated.emit({id: 77, url});
  await assert.rejects(result, /ambiguous/);
});

test('a delayed creation event cannot reuse an already claimed native id', async () => {
  const {chrome, calls} = fixture();
  const url = 'https://example.com/';
  const first = chrome.tabs.create({url});
  const second = chrome.tabs.create({url});
  calls[0].callback({id: 77, url});
  calls[1].callback();
  chrome.tabs.onCreated.emit({id: 77, url});
  chrome.tabs.onCreated.emit({id: 88, url});
  assert.equal((await first).id, 77);
  assert.equal((await second).id, 88);
});

test('window recovery asks for the last focused window even when another is listed first', async () => {
  const {chrome} = fixture();
  const tabs = [{id: 1, windowId: 8, active: true}, {id: 2, windowId: 7, active: true}];
  rescueQuery.value = async options => options.active && options.lastFocusedWindow ? [tabs[1]] : tabs;
  const win = await chrome.windows.getLastFocused();
  assert.equal(win.id, 7);
  assert.deepEqual(Array.from(win.tabs, tab => tab.id), [2]);
});

test('window recovery refuses ambiguous active tabs when the host ignores focus filters', async () => {
  const {chrome} = fixture();
  rescueQuery.value = async () => [{id: 1, windowId: 8, active: true}, {id: 2, windowId: 7, active: true}];
  assert.equal(await chrome.windows.getLastFocused(), null);
});

test('timeout recovery excludes same-URL tabs already open when the worker started', async () => {
  const {chrome, timers} = fixture();
  const url = 'https://example.com/';
  rescueQuery.value = async () => [{id: 42, windowId: 7, url}];
  const result = chrome.tabs.create({url});
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  await assert.rejects(result, /timed out/);
});

test('timeout recovery refuses two new tabs matching the same URL', async () => {
  const {chrome, timers} = fixture();
  const url = 'https://wanted.example/';
  const result = chrome.tabs.create({url});
  rescueQuery.value = async () => [{id: 1, url}, {id: 2, url}];
  await new Promise(resolve => setImmediate(resolve));
  for (const timer of [...timers]) timer();
  await assert.rejects(result, /timed out/);
});

test('a failed baseline query disables timeout recovery without blocking native creation', async () => {
  const {chrome, calls, timers} = fixture();
  const url = 'https://wanted.example/';
  rescueQuery.value = async () => { throw new Error('Unavailable'); };
  const result = chrome.tabs.create({url});
  assert.equal(calls.length, 1);
  await new Promise(resolve => setImmediate(resolve));
  rescueQuery.value = async () => [{id: 42, url}];
  for (const timer of [...timers]) timer();
  await assert.rejects(result, /timed out/);
});

test('a tab closed outside the worker loses its group before ID reuse', async () => {
  const {chrome} = fixture();
  const group = await chrome.tabs.group({tabIds: [42, 99]});
  chrome.tabs.onRemoved.emit(42);
  assert.equal((await chrome.tabs.get(42)).groupId, undefined);
  assert.equal((await chrome.tabs.get(99)).groupId, group);
});

test('a rejected broker close preserves the live tab group', async () => {
  let created = false;
  const {chrome} = fixture(async msg => {
    if (msg.op === 'close') return {error: 'Close denied'};
    created = true;
    return {windowId: 7, owner: 9};
  });
  rescueQuery.value = async () => created ? [{id: 42, windowId: 7}] : [];
  const tab = await chrome.tabs.create({active: false});
  const group = await chrome.tabs.group({tabIds: tab.id});
  await assert.rejects(chrome.tabs.remove(tab.id), /Close denied/);
  assert.equal((await chrome.tabs.get(tab.id)).groupId, group);
});

test('a mirrored group disappears only when its last tab leaves', async () => {
  const {chrome} = fixture();
  const first = await chrome.tabs.group({tabIds: [42, 99]});
  chrome.tabs.onRemoved.emit(42);
  assert.equal((await chrome.tabGroups.get(first)).id, first);
  await chrome.tabs.group({tabIds: 99, groupId: first});
  assert.equal((await chrome.tabs.get(99)).groupId, first);
  const second = await chrome.tabs.group({tabIds: 99});
  await assert.rejects(chrome.tabGroups.get(first), /No tab group/);
  await chrome.tabs.ungroup(99);
  await assert.rejects(chrome.tabGroups.get(second), /No tab group/);
  const last = await chrome.tabs.group({tabIds: 99});
  chrome.tabs.onRemoved.emit(99);
  await assert.rejects(chrome.tabGroups.get(last), /No tab group/);
});
