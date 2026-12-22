import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

const script = name => readFileSync(new URL(name, import.meta.url), 'utf8');
const spec = {permissions: ['privacy']};

function fixture() {
  const timers = new Set(), replies = [], requests = [];
  const on = () => ({addListener(fn) {this.send = fn;}});
  const events = on(), disconnected = on(), connected = on(), messages = on();
  const runtime = {
    id: 'test', getURL: path => 'chrome-extension://test' + path,
    getManifest: () => ({optional_permissions: ['privacy']}),
    onConnect: connected,
    connect({name}) {
      connected.send({name, sender:{id:'test', url:this.getURL('/popup.html')},
        onMessage:events, onDisconnect:disconnected, postMessage: a => messages.send(a)});
      return {onMessage:messages, onDisconnect:disconnected, postMessage:a => events.send(a), disconnect() {}};
    }
  };
  let incoming;
  const shared = {navigator:{userActivation:{isActive:true}}, setTimeout:fn => {timers.add(fn);return fn;},
    clearTimeout:fn => timers.delete(fn)};
  const chrome = {runtime, permissions:{request() {throw Error('native dialog');}}};
  vm.runInNewContext(script('access-host.js'), {...shared, crypto:{randomUUID:()=> 'ticket'},
    window:{open:url=>requests.push(JSON.parse(decodeURIComponent(url.split('access=')[1])))},
    chrome:{runtime,webview:{addEventListener:(_,fn)=>{incoming=fn;},postMessage:()=>{}}}});
  vm.runInNewContext(script('access.js'), {...shared, document:{}, chrome});
  return {timers, replies, requests, api:chrome.permissions, active:shared.navigator.userActivation,
    answer:result=>incoming({data:{ticket:'ticket',result}})};
}

test('late native answers cannot override expiry or answer a callback twice', async () => {
  const {api, timers, replies, requests, answer} = fixture();
  assert.equal(api.request(spec, value=>replies.push(value)), undefined);
  assert.equal(requests.length, 1);
  assert.equal(await api.request(spec), false);
  for (const fn of timers) fn();
  answer(true);
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(replies, [false]);
  assert.equal(timers.size, 0);
});

test('what Windows cannot give is refused in words', async () => {
  const {api, answer} = fixture();
  const decision = api.request(spec);
  answer({unavailable: ['history']});
  await assert.rejects(decision, /can't give: history/);
});

test('a gesture is needed and the first browser answer wins', async () => {
  const {api, active, requests, answer, timers} = fixture();
  active.isActive = false;
  assert.equal(await api.request(spec), false);
  assert.equal(requests.length, 0);
  active.isActive = true;
  const decision = api.request(spec);
  answer(true);
  answer(false);
  assert.equal(await decision, true);
  assert.equal(timers.size, 0);
});
