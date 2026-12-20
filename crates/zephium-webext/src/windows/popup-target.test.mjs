import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const template = readFileSync(new URL('./popup-target.js', import.meta.url), 'utf8');

function fixture({binding = {extensionId: 'fixture', tabId: 41, windowId: 77},
  protocol = 'chrome-extension:', host = 'fixture'} = {}) {
  const calls = [];
  const native = function (...args) {
    calls.push(args);
    if (typeof args[1] === 'function') { args[1]([{id: 1}]); return undefined; }
    return Promise.resolve([{id: 1}]);
  };
  const chrome = {tabs: {query: native}};
  const source = template.replace('__ZEPHIUM_BINDING__', JSON.stringify(binding));
  vm.runInNewContext(source, {chrome, location: {protocol, host}});
  return {chrome, native, calls};
}

const shapes = [
  ['lastFocusedNormal', {active: true, lastFocusedWindow: true, windowType: 'normal'}],
  ['lastFocusedApp', {active: true, lastFocusedWindow: true, windowType: 'app'}],
  ['normal', {active: true, windowType: 'normal'}],
  ['currentWindow', {active: true, currentWindow: true}]
];

test('all Dark Reader active-tab query shapes bind to the popup controller window', () => {
  for (const [name, shape] of shapes) {
    const {chrome, calls} = fixture();
    const query = {...shape, url: 'https://*/*'};
    const before = structuredClone(query);
    chrome.tabs.query(query);
    assert.equal(calls.length, 1, name);
    const passed = calls[0][0];
    assert.notEqual(passed, query, name);
    assert.deepEqual(query, before, `${name}: caller query is not mutated`);
    assert.equal(passed.windowId, 77, name);
    assert.equal(passed.active, true, name);
    assert.equal(passed.url, 'https://*/*', name);
    for (const key of ['currentWindow', 'lastFocusedWindow', 'windowType']) {
      assert.equal(key in passed, false, `${name}: ${key} removed`);
    }
  }
});

test('explicit windowId and non-active queries pass through untouched', () => {
  const {chrome, calls} = fixture();
  const explicit = {active: true, windowId: 5, currentWindow: true};
  chrome.tabs.query(explicit);
  assert.equal(calls[0][0], explicit);
  assert.deepEqual(calls[0][0], {active: true, windowId: 5, currentWindow: true});
  const inactive = {active: false, windowType: 'normal'};
  chrome.tabs.query(inactive);
  assert.equal(calls[1][0], inactive);
});

test('callback and promise query styles are preserved', async () => {
  const {chrome, calls} = fixture();
  let replied;
  chrome.tabs.query({active: true, lastFocusedWindow: true}, result => { replied = result; });
  assert.deepEqual(replied, [{id: 1}]);
  assert.equal(typeof calls[0][1], 'function');
  assert.equal(calls[0][0].windowId, 77);
  const result = await chrome.tabs.query({active: true, lastFocusedWindow: true});
  assert.deepEqual(result, [{id: 1}]);
  assert.equal(calls[1].length, 1);
  assert.equal(calls[1][0].windowId, 77);
});

test('invalid bindings or foreign documents leave the native query untouched', () => {
  for (const options of [
    {protocol: 'https:', host: 'fixture'},
    {protocol: 'chrome-extension:', host: 'other'},
    {binding: {extensionId: 'fixture', tabId: null, windowId: 77}},
    {binding: {extensionId: 'fixture', tabId: 41, windowId: 1.5}}
  ]) {
    const {chrome, native} = fixture(options);
    assert.equal(chrome.tabs.query, native);
  }
});
