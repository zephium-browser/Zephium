import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(
  new URL('../crates/zephium-engine/src/host/results_snapshot.js', import.meta.url),
  'utf8'
);

// A hidden grid has layout, but its lazy pictures only load when asked.
function grid(tab) {
  class Node {
    get nodeType() { return 1; }
    get firstChild() { return null; }
    get nextSibling() { return null; }
    get parentNode() { return this.link; }
  }
  class NodeList extends Array {
    item(i) { return this[i] ?? null; }
  }
  class Element extends Node {
    get localName() { return this.img ? 'a' : 'img'; }
    matches() { return false; }
    getAttribute(key) { return this[key] ?? null; }
    closest(selector) { return selector === 'a[href]' ? this.link : null; }
    querySelector(selector) { return selector.startsWith('img') ? this.img : null; }
    querySelectorAll() { return new NodeList(this.img); }
    getBoundingClientRect() { return this.box; }
  }
  class CSSStyleDeclaration {
    setProperty(key, value) { this[key] = value; }
  }
  class HTMLElement extends Element {
    get style() { return this.paint ??= new CSSStyleDeclaration(); }
  }
  class HTMLImageElement extends HTMLElement {
    get currentSrc() { return this.src; }
    get complete() { return this.loaded; }
    get naturalWidth() { return this.loaded ? 80 : 0; }
    get loading() { return this.mode; }
    set loading(value) { this.mode = value; }
  }
  const pictures = new NodeList();
  function add(left, width = 80, src = 'https://images.example/' + left) {
    const img = new HTMLImageElement();
    img.link = Object.assign(new HTMLElement(), { img, href: 'https://example.org/' + left });
    img.box = { left, right: left + width, top: 0, bottom: 60, width, height: 60 };
    pictures.push(img);
    return Object.assign(img, { mode: 'lazy', loaded: false, alt: 'Coast', src });
  }
  class Document {
    get readyState() { return "complete"; }
    querySelector() { return null; }
    querySelectorAll() { return tab === 'videos' ? pictures.map(img => img.link) : pictures; }
    elementFromPoint(x) { return pictures.find(img => img.box.left <= x && x < img.box.right); }
  }
  const read = runInNewContext(`const apply = Reflect.apply; ${source}; results`, {
    Node, NodeList, Element, HTMLElement, HTMLImageElement, Document, CSSStyleDeclaration,
    CharacterData: class {}, document: new Document(), location: { search: '?ia=' + tab },
    getComputedStyle: () => ({ visibility: 'visible' }),
    innerWidth: 640, innerHeight: 480, scrollX: 0, scrollY: 0,
  });
  return { add, read: count => read('duckduckgo', count) };
}

for (const tab of ['images', 'videos']) {
  test(`${tab} keep the load limit across reads when the grid changes`, () => {
    const { add, read } = grid(tab);
    const first = add(10), second = add(120), third = add(230);
    read(2);
    assert.deepEqual([first.loading, second.loading, third.loading], ['eager', 'eager', 'lazy']);
    first.box.left = -1;
    read(2);
    assert.equal(third.loading, 'lazy');
  });

  test(`${tab} load only the lazy tiles that fit`, () => {
    const { add, read } = grid(tab);
    const outside = add(600), small = add(0, 20);
    const invalid = tab === 'images' && add(30, 60, 'data:image/png,invalid');
    const ready = add(100), lazy = add(200), extra = add(300);
    ready.loaded = true;
    read(0);
    assert.equal(lazy.loading, 'lazy');
    const first = read(2);
    assert.match(first, /<!--loading-->/);
    assert.equal(lazy.loading, 'eager');
    lazy.loaded = true;
    const next = read(2);
    assert.doesNotMatch(next, /<!--loading-->/);
    assert.equal(next.match(/data-result-clip=/g).length, 2);
    assert.match(next, /example.org\/300/);
    assert.equal(ready.loading, 'lazy');
    for (const img of [outside, small, invalid, extra].filter(Boolean)) {
      assert.equal(img.loading, 'lazy');
      assert.equal(img.paint, undefined);
    }
  });
}

test('a malformed thumbnail cannot hide valid neighbours', () => {
  const { add, read } = grid('images');
  add(10).loaded = true;
  const bad = add(120);
  Object.defineProperty(bad, 'src', { get() { throw new Error('not an HTML image'); } });
  add(220).loaded = true;
  const html = read(3);
  assert.match(html, /example.org\/10/);
  assert.match(html, /example.org\/220/);
  assert.doesNotMatch(html, /example.org\/120/);
});
