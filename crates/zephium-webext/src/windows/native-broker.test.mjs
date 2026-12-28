import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./native-broker.js', import.meta.url), 'utf8');
// Values created inside the vm realm have different prototypes; compare plain copies.
const own = value => value === undefined ? undefined : JSON.parse(JSON.stringify(value));

function event() {
  const listeners = new Set();
  return {
    listeners,
    addListener: fn => listeners.add(fn),
    removeListener: fn => listeners.delete(fn),
    emit: (...args) => [...listeners].map(fn => fn(...args)),
  };
}

function fixture() {
  const listeners = {};
  const pagehide = [];
  const webview = {
    posted: [],
    addEventListener(type, fn) { (listeners[type] ||= []).push(fn); },
    postMessage(text) { webview.posted.push(JSON.parse(text)); },
    emit(value) { for (const fn of listeners.message || []) fn({data: value}); },
  };
  const runtime = {id: 'a'.repeat(32), onConnect: event()};
  const context = vm.createContext({
    chrome: {webview, runtime},
    addEventListener(type, fn) { if (type === 'pagehide') pagehide.push(fn); },
  });
  vm.runInContext(source, context);
  const connect = name => {
    const port = {
      name,
      onMessage: event(),
      onDisconnect: event(),
      sent: [],
      postMessage(message) { this.sent.push(message); },
      disconnect() {},
    };
    runtime.onConnect.emit(port);
    return port;
  };
  const pagehideNow = () => {
    for (const fn of pagehide.splice(0)) fn();
  };
  return {webview, runtime, connect, pagehideNow};
}

test('relays ports, messages and host disconnects', () => {
  const f = fixture();
  const port = f.connect('__zephiumNative');
  assert.deepEqual(own(port.sent), [{op: 'hello'}]);

  port.onMessage.emit({op: 'connect', port: 1, host: 'com.example.host'});
  assert.deepEqual(own(f.webview.posted.at(-1)), {
    kind: 'native', op: 'connect', channel: 1, host: 'com.example.host',
  });
  f.webview.emit({kind: 'native', op: 'connected', channel: 1});
  assert.deepEqual(own(port.sent.at(-1)), {op: 'connected', port: 1});

  port.onMessage.emit({op: 'message', port: 1, data: {a: 1}});
  assert.deepEqual(own(f.webview.posted.at(-1)), {
    kind: 'native', op: 'message', channel: 1, data: {a: 1},
  });
  f.webview.emit(JSON.stringify({kind: 'native', op: 'message', channel: 1, data: {b: 2}}));
  assert.deepEqual(own(port.sent.at(-1)), {op: 'message', port: 1, data: {b: 2}});

  f.webview.emit({kind: 'native', op: 'disconnect', channel: 1, error: 'Native host has exited.'});
  assert.deepEqual(own(port.sent.at(-1)), {
    op: 'disconnect', port: 1, error: 'Native host has exited.',
  });
  const count = port.sent.length;
  f.webview.emit({kind: 'native', op: 'message', channel: 1, data: {late: true}});
  assert.equal(port.sent.length, count);
});

test('ignores other ports and malformed frames', () => {
  const f = fixture();
  const other = f.connect('other');
  assert.deepEqual(own(other.sent), []);
  other.onMessage.emit({op: 'connect', port: 1, host: 'com.example.host'});
  assert.equal(f.webview.posted.length, 0);

  const port = f.connect('__zephiumNative');
  port.onMessage.emit({op: 'connect', port: '1', host: 'com.example.host'});
  port.onMessage.emit({op: 'connect', port: 1});
  port.onMessage.emit({op: 'send', requestId: 1, host: 5});
  port.onMessage.emit(null);
  f.webview.emit({kind: 'other', op: 'connected', channel: 1});
  f.webview.emit('not json');
  assert.equal(f.webview.posted.length, 0);
  assert.equal(port.sent.length, 1);
});

test('maps one-shot requests and replies to local ids', () => {
  const f = fixture();
  const port = f.connect('__zephiumNative');
  port.onMessage.emit({
    op: 'send', requestId: 1, host: 'com.example.host', message: {op: 'echo'},
  });
  assert.deepEqual(own(f.webview.posted.at(-1)), {
    kind: 'native', op: 'send', requestId: 1, host: 'com.example.host', message: {op: 'echo'},
  });
  f.webview.emit({kind: 'native', op: 'reply', requestId: 1, data: {ok: true}});
  assert.deepEqual(own(port.sent.at(-1)), {op: 'reply', requestId: 1, data: {ok: true}});

  port.onMessage.emit({
    op: 'send', requestId: 2, host: 'com.example.host', message: {op: 'bad'},
  });
  f.webview.emit({
    kind: 'native', op: 'reply', requestId: 2,
    error: 'Specified native messaging host not found.',
  });
  assert.deepEqual(own(port.sent.at(-1)), {
    op: 'reply', requestId: 2, error: 'Specified native messaging host not found.',
  });
  const count = port.sent.length;
  f.webview.emit({kind: 'native', op: 'reply', requestId: 99, data: 1});
  assert.equal(port.sent.length, count);
});

test('port disconnect disconnects its channels and cancels pending requests', () => {
  const f = fixture();
  const first = f.connect('__zephiumNative');
  const second = f.connect('__zephiumNative');
  first.onMessage.emit({op: 'connect', port: 1, host: 'com.example.host'});
  first.onMessage.emit({op: 'connect', port: 2, host: 'com.example.host'});
  first.onMessage.emit({op: 'send', requestId: 1, host: 'com.example.host', message: {x: 1}});
  second.onMessage.emit({op: 'connect', port: 1, host: 'com.example.host'});
  assert.deepEqual(own(f.webview.posted.slice(-1)), [{
    kind: 'native', op: 'connect', channel: 3, host: 'com.example.host',
  }]);

  f.webview.posted.length = 0;
  first.onDisconnect.emit();
  assert.deepEqual(own(f.webview.posted), [
    {kind: 'native', op: 'disconnect', channel: 1},
    {kind: 'native', op: 'disconnect', channel: 2},
    {kind: 'native', op: 'cancel', requestId: 1},
  ]);

  f.webview.emit({kind: 'native', op: 'connected', channel: 3});
  assert.deepEqual(own(second.sent.at(-1)), {op: 'connected', port: 1});
  const count = first.sent.length;
  f.webview.emit({kind: 'native', op: 'message', channel: 1, data: {late: true}});
  assert.equal(first.sent.length, count);
});

test('pagehide disconnects channels and cancels requests', () => {
  const f = fixture();
  const port = f.connect('__zephiumNative');
  port.onMessage.emit({op: 'connect', port: 1, host: 'com.example.host'});
  port.onMessage.emit({op: 'send', requestId: 1, host: 'com.example.host', message: {x: 1}});
  f.webview.posted.length = 0;
  f.pagehideNow();
  assert.deepEqual(own(f.webview.posted), [
    {kind: 'native', op: 'disconnect', channel: 1},
    {kind: 'native', op: 'cancel', requestId: 1},
  ]);
});
