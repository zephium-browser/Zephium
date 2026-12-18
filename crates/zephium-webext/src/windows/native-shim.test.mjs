import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./native-shim.js', import.meta.url), 'utf8');
// Values created inside the vm realm have different prototypes; compare plain copies.
const own = value => value === undefined ? undefined : JSON.parse(JSON.stringify(value));

function event() {
  const listeners = new Set();
  return {
    listeners,
    addListener: fn => { if (typeof fn === 'function') listeners.add(fn); },
    removeListener: fn => listeners.delete(fn),
    hasListener: fn => listeners.has(fn),
    emit: (...args) => [...listeners].map(fn => fn(...args)),
  };
}

function fixture(manifest = {permissions: ['nativeMessaging']}) {
  const connections = [];
  const timers = new Map();
  let nextTimer = 0;
  const runtime = {
    id: 'a'.repeat(32),
    getManifest: () => manifest,
    getURL: path => `chrome-extension://${'a'.repeat(32)}/${String(path).replace(/^\/+/, '')}`,
    connect(info) {
      const port = {
        name: info?.name,
        onMessage: event(),
        onDisconnect: event(),
        sent: [],
        disconnected: false,
        postMessage(message) {
          if (this.disconnected) throw new Error('Attempting to use a disconnected port object');
          this.sent.push(message);
        },
        disconnect() { this.disconnected = true; },
      };
      connections.push(port);
      return port;
    },
  };
  const context = vm.createContext({
    chrome: {runtime},
    setTimeout: (fn, ms) => { const id = ++nextTimer; timers.set(id, {fn, ms}); return id; },
    clearTimeout: id => { timers.delete(id); },
  });
  vm.runInContext(source, context);
  const runTimers = () => {
    for (const [id, timer] of [...timers]) {
      timers.delete(id);
      timer.fn();
    }
  };
  return {chrome: {runtime}, runtime, connections, timers, runTimers};
}

test('contexts without the permission keep Chromium native messaging untouched', () => {
  const absent = fixture({permissions: ['storage']});
  assert.equal(absent.runtime.connectNative, undefined);
  assert.equal(absent.runtime.sendNativeMessage, undefined);
  assert.equal(absent.connections.length, 0);

  const optional = fixture({permissions: [], optional_permissions: ['nativeMessaging']});
  assert.equal(typeof optional.runtime.connectNative, 'function');
  assert.equal(typeof optional.runtime.sendNativeMessage, 'function');
});

test('connectNative queues messages until the broker and host handshake complete', () => {
  const f = fixture();
  const port = f.chrome.runtime.connectNative('com.example.host');
  assert.equal(port.name, 'com.example.host');
  assert.equal(f.connections.length, 1);
  assert.equal(f.connections[0].name, '__zephiumNative');
  assert.deepEqual(own(f.connections[0].sent), []);

  port.postMessage({step: 1});
  port.postMessage({step: 2});
  assert.deepEqual(own(f.connections[0].sent), []);

  f.connections[0].onMessage.emit({op: 'hello'});
  assert.deepEqual(own(f.connections[0].sent), [
    {op: 'connect', port: 1, host: 'com.example.host'},
  ]);

  f.connections[0].onMessage.emit({op: 'connected', port: 1});
  assert.deepEqual(own(f.connections[0].sent.slice(1)), [
    {op: 'message', port: 1, data: {step: 1}},
    {op: 'message', port: 1, data: {step: 2}},
  ]);

  const received = [];
  port.onMessage.addListener(value => received.push(value));
  f.connections[0].onMessage.emit({op: 'message', port: 1, data: {pong: true}});
  assert.deepEqual(own(received), [{pong: true}]);

  port.postMessage({step: 3});
  assert.deepEqual(own(f.connections[0].sent.at(-1)), {
    op: 'message', port: 1, data: {step: 3},
  });
});

test('host disconnect reports lastError only during onDisconnect and disconnects the port', () => {
  const f = fixture();
  const port = f.chrome.runtime.connectNative('com.example.host');
  const broker = f.connections[0];
  broker.onMessage.emit({op: 'hello'});
  broker.onMessage.emit({op: 'connected', port: 1});
  let errorDuring;
  port.onDisconnect.addListener(() => { errorDuring = f.runtime.lastError?.message; });
  broker.onMessage.emit({op: 'disconnect', port: 1, error: 'Native host has exited.'});
  assert.equal(errorDuring, 'Native host has exited.');
  assert.equal(f.runtime.lastError, undefined);
  assert.throws(() => port.postMessage({x: 1}), /disconnected port/);
  assert.equal(broker.disconnected, true);
});

test('connectNative validates the host and serializes messages before queueing', () => {
  const f = fixture();
  assert.throws(() => f.chrome.runtime.connectNative(''), /host name must be a string/);
  assert.throws(() => f.chrome.runtime.connectNative(5), /host name must be a string/);
  assert.equal(f.connections.length, 0);

  const port = f.chrome.runtime.connectNative('com.example.host');
  const broker = f.connections[0];
  broker.onMessage.emit({op: 'hello'});
  broker.onMessage.emit({op: 'connected', port: 1});
  assert.throws(() => port.postMessage(undefined), /message is undefined/);
  const circular = {};
  circular.self = circular;
  assert.throws(() => port.postMessage(circular), /not JSON-serializable/);
  assert.deepEqual(own(broker.sent), [{op: 'connect', port: 1, host: 'com.example.host'}]);
});

test('sendNativeMessage resolves a promise and closes its broker port', async () => {
  const f = fixture();
  const pending = f.chrome.runtime.sendNativeMessage('com.example.host', {op: 'echo', n: 1});
  const broker = f.connections[0];
  assert.deepEqual(own(broker.sent), []);
  broker.onMessage.emit({op: 'hello'});
  assert.deepEqual(own(broker.sent), [
    {op: 'send', requestId: 1, host: 'com.example.host', message: {op: 'echo', n: 1}},
  ]);
  broker.onMessage.emit({op: 'reply', requestId: 1, data: {ok: true}});
  assert.deepEqual(own(await pending), {ok: true});
  assert.equal(broker.disconnected, true);
});

test('sendNativeMessage errors reject promises and use callback lastError lifetime', async () => {
  const f = fixture();
  const pending = f.chrome.runtime.sendNativeMessage('com.example.host', {x: 1});
  const broker = f.connections[0];
  broker.onMessage.emit({op: 'hello'});
  broker.onMessage.emit({op: 'reply', requestId: 1, error: 'Specified native messaging host not found.'});
  await assert.rejects(pending, /not found/);

  const g = fixture();
  let called = 0;
  let seen = 'unset';
  const result = g.chrome.runtime.sendNativeMessage('com.example.host', {x: 1}, () => {
    called += 1;
    seen = g.runtime.lastError?.message;
  });
  assert.equal(result, undefined);
  const callbackBroker = g.connections[0];
  callbackBroker.onMessage.emit({op: 'hello'});
  callbackBroker.onMessage.emit({
    op: 'reply',
    requestId: 1,
    error: 'Access to the specified native messaging host is forbidden.',
  });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(called, 1);
  assert.equal(seen, 'Access to the specified native messaging host is forbidden.');
  assert.equal(g.runtime.lastError, undefined);

  const h = fixture();
  let syncError;
  h.chrome.runtime.sendNativeMessage('', {x: 1}, () => {
    syncError = h.runtime.lastError?.message;
  });
  assert.match(syncError, /host name must be a string/);
  assert.equal(h.connections.length, 0);
});

test('the broker connection retries while the hidden host page is still loading', async () => {
  const f = fixture();
  const pending = f.chrome.runtime.sendNativeMessage('com.example.host', {x: 1});
  assert.equal(f.connections.length, 1);
  f.connections[0].onDisconnect.emit();
  assert.equal(f.timers.size, 1);
  assert.equal([...f.timers.values()][0].ms, 50);
  f.runTimers();
  assert.equal(f.connections.length, 2);
  f.connections[1].onMessage.emit({op: 'hello'});
  assert.deepEqual(own(f.connections[1].sent), [
    {op: 'send', requestId: 1, host: 'com.example.host', message: {x: 1}},
  ]);
  f.connections[1].onMessage.emit({op: 'reply', requestId: 1, data: 'ok'});
  assert.equal(await pending, 'ok');
});

test('a broker disconnect after the handshake surfaces its error', () => {
  const f = fixture();
  const port = f.chrome.runtime.connectNative('com.example.host');
  const broker = f.connections[0];
  broker.onMessage.emit({op: 'hello'});
  broker.onMessage.emit({op: 'connected', port: 1});
  let reason;
  port.onDisconnect.addListener(() => { reason = f.runtime.lastError?.message; });
  f.runtime.lastError = {message: 'Native host has exited.'};
  broker.onDisconnect.emit();
  delete f.runtime.lastError;
  assert.equal(reason, 'Native host has exited.');
});
