import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./window-remove.js', import.meta.url), 'utf8');
function fixture() {
  const removed = [], nativeRemoved = [];
  const tabsByWindow = new Map([[3, [{id: 30, windowId: 3}]], [4, [{id: 40, windowId: 4}, {id: 41, windowId: 4}]]]);
  const chrome = {
    runtime: {},
    windows: {remove: async id => { nativeRemoved.push(id); }},
    tabs: {
      query: async ({windowId}) => tabsByWindow.get(windowId) ?? [],
      remove: async ids => { removed.push(ids); }
    }
  };
  vm.runInNewContext(source, {chrome});
  return {chrome, removed, nativeRemoved};
}

test('removing a window closes its tabs and never reaches the native window close', async () => {
  const {chrome, removed, nativeRemoved} = fixture();
  assert.equal(await chrome.windows.remove(3), undefined);
  await chrome.windows.remove(4);
  assert.deepEqual(removed, [[30], [40, 41]]);
  assert.deepEqual(nativeRemoved, []);
});

test('the callback form settles and reports unknown or invalid windows through lastError', async () => {
  const {chrome, removed, nativeRemoved} = fixture();
  const settle = id => new Promise(resolve => {
    assert.equal(chrome.windows.remove(id, () => resolve(chrome.runtime.lastError?.message)), undefined);
  });
  assert.deepEqual(await Promise.all([settle(3), settle(9), settle('3')]),
    [undefined, 'No window with id: 9.', 'windowId must be an integer.']);
  assert.equal('lastError' in chrome.runtime, false);
  await assert.rejects(chrome.windows.remove(9), /No window with id: 9/);
  assert.deepEqual(removed, [[30]]);
  assert.deepEqual(nativeRemoved, []);
});

test('documents without extension window access are left alone', () => {
  vm.runInNewContext(source, {});
  const chrome = {webview: {}};
  vm.runInNewContext(source, {chrome});
  assert.deepEqual(Object.keys(chrome), ['webview']);
});
