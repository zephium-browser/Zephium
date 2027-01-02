// The blocker's page script hides an element the moment it is picked, so the
// person sees the effect before the choice is saved. That temporary hide must
// end with the picking session when no saved personal rule replaced it.
import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = name =>
  readFileSync(
    new URL(`../crates/zephium-engine/src/host/${name}`, import.meta.url),
    'utf8'
  );

// Just enough of a document for the picker: one addressable element, an
// adopted-sheets slot, and the global listeners the page script installs.
function fixture() {
  class Style {
    values = new Map();
    priorities = new Map();
    setProperty(name, value, priority) {
      this.values.set(name, String(value));
      this.priorities.set(name, priority ?? '');
    }
    getPropertyValue(name) {
      return this.values.get(name) ?? '';
    }
    getPropertyPriority(name) {
      return this.priorities.get(name) ?? '';
    }
    removeProperty(name) {
      this.values.delete(name);
      this.priorities.delete(name);
    }
  }
  class Element {
    constructor(localName) {
      this.localName = localName;
      this.style = new Style();
      this.attributes = new Map();
      this.classList = [];
      this.children = [];
      this.connected = true;
    }
    append(...nodes) {
      this.children.push(...nodes);
    }
    setAttribute(name, value) {
      this.attributes.set(name, String(value));
    }
    getAttribute(name) {
      return this.attributes.get(name) ?? null;
    }
    get shadowRoot() { return this.root ?? null; }
    attachShadow() {
      this.root = new Element('#shadow-root');
      return this.root;
    }
    removeAttribute(name) { this.attributes.delete(name); }
    contains(other) { return this === other; }
    matches(selector) { return selector === '#' + this.getAttribute('id'); }
    remove() {
      this.connected = false;
    }
    getRootNode() { return this.nodeType === 11 ? this : document; }
    get isConnected() {
      return this.connected;
    }
    getBoundingClientRect() {
      return { left: 10, top: 10, right: 110, bottom: 60, width: 100, height: 50 };
    }
    addEventListener() {}
    querySelectorAll() {
      return [];
    }
  }
  class HTMLElement extends Element {
    focus() {}
  }
  class SVGElement extends Element {}
  class Document {
    documentElement = new HTMLElement('html');
    body = new HTMLElement('body');
    head = null;
    hidden = false;
    baseURI = 'https://example.test/';
    activeElement = null;
    sheets = [];
    listeners = new Map();
    createTreeWalker(root) {
      let i = 0;
      return { root, currentNode: root, nextNode() { return root.children[i++] ?? null; } };
    }
    createElement(tag) {
      return new HTMLElement(tag);
    }
    elementFromPoint() {
      return victim;
    }
    querySelectorAll(selector) {
      return selector === '[id="victim"]' ? [victim] : [];
    }
    addEventListener(kind, listener) {
      this.listeners.set(kind, listener);
    }
  }
  Object.defineProperty(Document.prototype, 'adoptedStyleSheets', {
    get() {
      return this.sheets;
    },
    set(value) {
      this.sheets = value;
    },
  });
  class CSSStyleSheet {
    cssRules = [];
    replaceSync(text) {
      this.text = text;
    }
    insertRule(rule, index) {
      this.cssRules.splice(index, 0, rule);
      return index;
    }
  }
  let mutate;
  const idle = new Map();
  class MutationObserver {
    constructor(callback) { this.callback = callback; }
    observe() { mutate = this.callback; }
    disconnect() { mutate = undefined; }
  }
  const document = new Document();
  const victim = new HTMLElement('div');
  victim.setAttribute('id', 'victim');
  const listeners = new Map();
  const context = {
    document,
    location: { href: 'https://example.test/page' },
    CSSStyleSheet,
    Document,
    Element,
    HTMLElement,
    SVGElement,
    MutationObserver,
    Node: { ELEMENT_NODE: 1, TEXT_NODE: 3, DOCUMENT_FRAGMENT_NODE: 11 },
    NodeFilter: { SHOW_ELEMENT: 1 },
    requestIdleCallback(callback) { idle.set(callback, callback); return callback; },
    cancelIdleCallback(callback) { idle.delete(callback); },
    crypto: webcrypto,
    performance,
    setTimeout,
    clearTimeout,
    AbortController,
    requestAnimationFrame: () => 1,
    cancelAnimationFrame() {},
    getComputedStyle: () => ({ display: 'block' }),
    addEventListener: (kind, listener) => listeners.set(kind, listener),
    console,
  };
  context.globalThis = context;
  runInNewContext(`${source('picker_kit.js')}\n${source('content_style.js')}`, context);
  return { api: context.__zephium_content_style_v1__, victim, listeners, document, idle,
    mutate: record => mutate?.([record]),
    flush() {
      const jobs = [...idle.keys()];
      idle.clear();
      for (const job of jobs) job(null);
    },
  };
}

test('ending a picking session restores an element hidden only for it', () => {
  const { api, victim, listeners } = fixture();
  const { token, url } = api.inspect();
  assert.equal(api.startPicker(token, url, '0000000000000001'), true);
  const event = {
    isTrusted: true,
    clientX: 50,
    clientY: 30,
    preventDefault() {},
    stopImmediatePropagation() {},
  };
  listeners.get('click')(event);
  assert.equal(victim.style.getPropertyValue('display'), 'none');
  listeners.get('keydown')({ ...event, key: 'Escape' });
  assert.equal(
    victim.style.getPropertyValue('display'),
    '',
    'a temporary hide must not outlive its picking session'
  );
});

test('removal works with generic hiding off and queued work respects pause', () => {
  for (const pause of [false, true]) {
    const { api, victim, mutate, flush, idle } = fixture();
    const { token, url } = api.inspect();
    assert.ok(api.subscription(token, url, '0000000000000001', 'a'.repeat(64), '', false, '',
      JSON.stringify([['#victim', 'remove']])));
    flush();
    mutate({ type: 'attributes', target: victim });
    if (pause) assert.ok(api.subscription(token, url, '0000000000000002', 'b'.repeat(64), '', false, ''));
    flush();
    assert.equal(victim.isConnected, pause);
    assert.equal(idle.size, 0);
  }
});

test('late text, recycled boxes, visibility and mutation floods share one idle walk', () => {
  const { api, document, victim, mutate, flush, idle } = fixture();
  const { token, url } = api.inspect();
  const text = { nodeType: 3, parentElement: victim, data: 'Advertisement', get length() { return this.data.length; } };
  victim.append(text);
  const actions = [['#victim', { filter: { steps: [{ text: 'Advertisement' }], remove: false, style: null } }]];
  assert.ok(api.subscription(token, url, '0000000000000001', 'a'.repeat(64), '', false, '', JSON.stringify(actions)));
  flush();
  const edit = () => mutate({ type: 'characterData', target: text });
  for (let n = 0; n < 10000; n++) edit();
  assert.equal(idle.size, 1);
  flush();
  const marker = [...victim.attributes.keys()].find(name => name.startsWith('data-'));
  assert.ok(marker && document.sheets[0].cssRules.some(rule => rule.includes(marker)));
  text.data = 'Forecast';
  edit();
  flush();
  assert.ok(!victim.attributes.has(marker));
  text.data = 'Advertisement' + 'x'.repeat(8192);
  edit();
  flush();
  assert.ok(!victim.attributes.has(marker));
  document.hidden = true;
  document.listeners.get('visibilitychange')();
  edit();
  assert.equal(idle.size, 0);
});

test('open roots share only scoped hides and pause clears even detached roots', () => {
  const { api, document, victim, flush, idle, mutate } = fixture();
  const { token, url } = api.inspect();
  const root = host => Object.assign(host.attachShadow(), {
    nodeType: 11, adoptedStyleSheets: ['page'], firstElementChild: true,
  });
  const first = root(victim);
  // A custom element can override the property to point at its own parent.
  // Discovery must use only the browser's real open root.
  Object.defineProperty(victim, 'shadowRoot', { value: document.documentElement });
  document.documentElement.append(victim);
  document.documentElement.firstElementChild = victim;
  const inner = document.createElement('card');
  root(inner);
  first.append(inner);
  const actions = JSON.stringify([['.sponsored', 'shadow']]);
  assert.ok(api.subscription(token, url, '0000000000000001', 'a'.repeat(64), '.ordinary{}', false, '', actions));
  for (let i = 0; i < 10 && idle.size; i++) flush();
  const sheet = first.adoptedStyleSheets[1];
  assert.ok(sheet?.text.includes('.sponsored{display:none!important}'));
  assert.ok(!sheet.text.includes('.ordinary'));
  assert.deepEqual([...inner.shadowRoot.adoptedStyleSheets], ['page', sheet]);
  const late = document.createElement('card');
  late.nodeType = 1;
  root(late);
  mutate({ type: 'childList', target: first, addedNodes: [late] });
  flush();
  assert.equal(late.shadowRoot.adoptedStyleSheets[1], sheet);
  victim.connected = false;
  assert.ok(api.subscription(token, url, '0000000000000002', 'b'.repeat(64), '', false, ''));
  assert.equal(sheet.text, '');
  assert.equal(idle.size, 0);
});

test('a page out of sight says so, and its late names are still asked for', async () => {
  const { api, document, victim, mutate, flush } = fixture();
  const { token, url } = api.inspect();
  const key = 'a'.repeat(64);
  victim.id = 'victim';
  victim.nodeType = 1;
  assert.ok(api.subscription(token, url, '0000000000000001', key, '', true, ''));
  flush();
  const seen = name => { document.hidden = !name; document.listeners.get('visibilitychange')(); };
  const pull = api.pullGeneric(token, url, key);
  seen(false);
  assert.equal(await pull, 'hidden');
  const again = api.pullGeneric(token, url, key);
  seen(true);
  document.documentElement.append(victim);
  mutate({ type: 'childList', target: document.documentElement, addedNodes: [victim] });
  flush();
  assert.deepEqual(JSON.parse(await again).tokens, ['#victim']);
  // Anything else that ends it is an end.
  assert.ok(api.applyGeneric(token, url, key, 1, []));
  const last = api.pullGeneric(token, url, key);
  assert.ok(api.subscription(token, url, '0000000000000002', 'b'.repeat(64), '', false, ''));
  assert.equal(await last, null);
});
