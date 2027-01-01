// Copied words are found again by what stood around them. A wrong place among
// several would be marked without a word, so the choice is checked here.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(
  new URL(
    '../crates/zephium-engine/src/platform/page_reader_recipes.js',
    import.meta.url
  ),
  'utf8'
);

// Just enough of a document for the two recipes: text nodes in order, each
// with its own element, ranges over them and a selection.
function page(texts, { active = null } = {}) {
  const found = [];
  const nodes = texts.map((data, order) => {
    const parentElement = {
      tagName: 'P',
      parentElement: null,
      scrollIntoView: () => found.push(order),
    };
    return { data, order, parentElement };
  });
  const compare = (node, offset, [other, at]) =>
    Math.sign(node.order - other.order || offset - at);
  class Range {
    setStart(node, offset) {
      this.startContainer = node;
      this.startOffset = offset;
    }
    setEnd(node, offset) {
      this.endContainer = node;
      this.endOffset = offset;
    }
    // Asked only of a range that holds nothing.
    comparePoint(node, offset) {
      return compare(node, offset, [this.startContainer, this.startOffset]);
    }
    getBoundingClientRect() {
      return { top: 0 };
    }
  }
  let chosen = null;
  const document = {
    body: {},
    documentElement: {},
    activeElement: active,
    createRange: () => new Range(),
    createTreeWalker: (_root, _show, filter) => {
      const kept = nodes.filter(node => filter.acceptNode(node) === 1);
      let at = 0;
      return { nextNode: () => kept[at++] ?? null };
    },
  };
  class Element {
    getBoundingClientRect() {
      return { height: 10 };
    }
    querySelectorAll() {
      return [];
    }
  }
  const context = {
    document,
    addEventListener: () => {},
    Element,
    Document: class {
      querySelectorAll() {
        return [];
      }
    },
    NodeFilter: { SHOW_TEXT: 4, FILTER_ACCEPT: 1, FILTER_REJECT: 2 },
    getComputedStyle: () => ({ backgroundColor: '' }),
    getSelection: () => ({
      isCollapsed: chosen === null,
      rangeCount: chosen ? 1 : 0,
      getRangeAt: () => chosen,
    }),
    matchMedia: () => ({ matches: true }),
    performance: { now: () => 0 },
    innerHeight: 800,
    pickerKit: null,
  };
  runInNewContext(source, context);
  const { recipe } = context.__zephiumPageAssistV1;
  return {
    recipe,
    select(first, from, last, to) {
      chosen = new Range();
      chosen.setStart(nodes[first], from);
      chosen.setEnd(nodes[last], to);
    },
    spot() {
      const answer = recipe('Q1:spot');
      return answer === 'N' ? null : JSON.parse(answer.slice(2));
    },
    // The text node the mark went to, or null when none was found.
    mark(quote) {
      found.length = 0;
      const answer = recipe('Q1:mark:' + JSON.stringify(quote));
      return answer === '0' ? null : found[0];
    },
  };
}

const list = ['Buy  apples\n', 'today. ', 'Sell apples tomorrow. ', 'Keep apples.'];

test('of several places the one with the same surroundings is taken', () => {
  const doc = page(list);
  assert.equal(doc.mark('apples'), 0);
  assert.equal(doc.mark({ q: 'apples', b: 'Sell ', a: ' tomorrow' }), 2);
  assert.equal(doc.mark({ q: 'apples', b: 'today.Sell', a: '' }), 2);
  assert.equal(doc.mark({ q: 'apples', b: 'tomorrow.\n\nKeep', a: '.' }), 3);
  assert.equal(doc.mark({ q: 'apples', b: '', a: 'tomorrow.' }), 2);
  assert.equal(doc.mark({ q: 'pears', b: 'Sell ', a: '' }), null);
  assert.equal(doc.recipe('Q1:mark:{"q":"apples","b":1,"a":""}'), 'E');
});

test('a selection says where it stands, and is found there again', () => {
  const doc = page(list);
  doc.select(2, 5, 2, 11);
  const [before, text, after] = doc.spot();
  assert.deepEqual(
    [before, text, after],
    ['Buy apples today. Sell ', 'apples', ' tomorrow. Keep apples.']
  );
  assert.equal(doc.mark({ q: text, b: before, a: after }), 2);
  // Over two elements, with the white space at its ends left out.
  doc.select(0, 3, 1, 7);
  assert.deepEqual(doc.spot(), [
    'Buy ',
    'apples today.',
    ' Sell apples tomorrow. Keep apples.',
  ]);
  doc.select(1, 0, 1, 0);
  assert.equal(doc.spot(), null);
});

test('long words keep their beginning, and no half of a character', () => {
  const doc = page(['x'.repeat(300), '\u{1f34e}'.repeat(300)]);
  doc.select(0, 1, 1, 600);
  const [before, text, after] = doc.spot();
  assert.equal(before, 'x');
  assert.equal(text, 'x'.repeat(299) + '\u{1f34e}'.repeat(50));
  assert.equal(after, '\u{1f34e}'.repeat(100));
});

test('a field has no place to go back to, and a protected one says nothing', () => {
  const field = (start, end, name = null) => ({
    tagName: 'INPUT',
    type: 'text',
    id: '',
    selectionStart: start,
    selectionEnd: end,
    getAttribute: key => (key === 'name' ? name : null),
  });
  // A selection of its own, and a card number that merely has the keyboard.
  for (const active of [field(0, 3), field(0, 0, 'cardNumber')]) {
    const doc = page(list, { active });
    doc.select(2, 5, 2, 11);
    assert.equal(doc.spot(), null);
  }
  const doc = page(list, { active: field(2, 2) });
  doc.select(2, 5, 2, 11);
  assert.equal(doc.spot()[1], 'apples');
});

// Just enough of a document for what is under the hand: elements with their
// words, and the field, button or link one stands in.
function hand(build) {
  const element = (localName, more, ...inside) => {
    const made = {
      nodeType: 1,
      localName,
      tagName: localName.toUpperCase(),
      id: '',
      type: '',
      classList: [],
      parentElement: null,
      getAttribute: name => made[name] ?? null,
      get children() {
        return inside.filter(node => node.nodeType === 1);
      },
      get childNodes() {
        return inside;
      },
      get textContent() {
        return inside.map(node => node.data ?? node.textContent).join('');
      },
      checkVisibility: () => true,
      querySelector: () => null,
      matches: selector =>
        selector.startsWith('[role~=') &&
        (['textbox', 'searchbox', 'combobox'].includes(made.role) ||
          made['aria-multiline'] === 'true'),
      closest(selector) {
        if (selector.startsWith('[role~=')) {
          for (let node = made; node; node = node.parentElement) {
            if (node.matches(selector)) return node;
          }
          return null;
        }
        const is = selector.startsWith('label')
          ? 'label'
          : selector.startsWith('input')
            ? 'field'
            : selector.startsWith('button')
              ? 'button'
              : selector.startsWith('a[')
                ? 'link'
                : 'picture';
        for (let node = made; node; node = node.parentElement) {
          if (node.is === is) return node;
        }
        return null;
      },
      inside: inside.map(node =>
        typeof node === 'string' ? { nodeType: 3, data: node } : node
      ),
      ...more,
    };
    inside = made.inside;
    for (const node of inside) node.parentElement = made;
    return made;
  };
  const target = build(element);
  const context = {
    document: {
      body: {},
      documentElement: {},
      elementFromPoint: () => target,
      createTreeWalker: (root, _show, filter) => {
        const kept = [];
        const walk = node => {
          const taken = filter.acceptNode(node);
          if (taken === 1) kept.push(node);
          if (taken !== 2) (node.inside ?? []).forEach(walk);
        };
        root.inside.forEach(walk);
        let at = 0;
        return { nextNode: () => kept[at++] ?? null };
      },
    },
    addEventListener: () => {},
    Element: class {
      getBoundingClientRect() {
        return { left: 1, top: 2, width: 30, height: 10 };
      }
      querySelectorAll() {
        return [];
      }
    },
    Document: class {
      querySelectorAll() {
        return [];
      }
    },
    NodeFilter: {
      SHOW_ELEMENT: 1,
      SHOW_TEXT: 4,
      FILTER_ACCEPT: 1,
      FILTER_REJECT: 2,
      FILTER_SKIP: 3,
    },
    getComputedStyle: () => ({ display: 'block' }),
    innerWidth: 800,
    innerHeight: 600,
    pickerKit: {
      candidate: () => ({ count: 1, selector: 'x' }),
      capital: text => text,
      describe: () => 'part',
      words: () => '',
    },
  };
  runInNewContext(source, context);
  return context.__zephiumPageAssistV1.recipe('Q1:under:[0.5,0.5]');
}

test('what somebody is writing is never read from under their hand', () => {
  const draft = 'I will leave him';
  const cases = {
    'a field with a value': e =>
      e('input', { is: 'field', type: 'text', value: draft, name: 'note' }),
    'a field and the label around it': e => {
      const field = e('textarea', { is: 'field', value: draft }, draft);
      const label = e('label', { is: 'label', control: field }, 'Note', field);
      field.labels = [label];
      return field;
    },
    'an editable part': e =>
      e('div', { is: 'field', isContentEditable: true }, draft),
    'what stands around an editable part': e =>
      e(
        'section',
        {},
        e('p', {}, 'New message'),
        e('div', { isContentEditable: true }, e('p', {}, draft))
      ),
    'a link around one': e =>
      e('a', { is: 'link' }, 'Open', e('div', { isContentEditable: true }, draft)),
    'a button around a field': e =>
      e('div', { is: 'button' }, 'Send', e('textarea', {}, draft)),
    'what stands around an editor drawn as ordinary parts': e =>
      e(
        'main',
        {},
        e('h2', {}, 'main.rs'),
        e('div', { role: 'textbox' }, e('div', {}, draft))
      ),
    'what stands around one with several lines': e =>
      e(
        'main',
        {},
        e('div', { 'aria-multiline': 'true' }, e('div', {}, draft))
      ),
    'what stands around a search with its words in it': e =>
      e(
        'header',
        {},
        e('div', { role: 'searchbox' }, draft),
        e('div', { role: 'combobox' }, draft)
      ),
    'a line inside such an editor': e => {
      const line = e('div', {}, draft);
      e('div', { role: 'textbox' }, line);
      return line;
    },
    'a page that is editable as a whole': e =>
      e('p', { isContentEditable: true }, draft),
  };
  for (const [what, build] of Object.entries(cases)) {
    const answer = hand(build);
    assert.ok(answer.startsWith('U:{'), `${what}: ${answer}`);
    assert.ok(!answer.includes(draft), `${what}: ${answer}`);
  }
  const said = JSON.parse(hand(cases['a field and the label around it']).slice(2));
  assert.deepEqual([said.k, said.l, said.t], ['field', 'Note', '']);
  const around = hand(cases['what stands around an editable part']);
  assert.equal(JSON.parse(around.slice(2)).t, 'New message');
});

// The limit of it: nothing tells this one from a page's own text.
test('an editor that says nothing of itself is read like text', () => {
  const said = hand(e =>
    e('main', {}, e('div', { class: 'editor' }, e('div', {}, 'let tide = 3;')))
  );
  assert.equal(JSON.parse(said.slice(2)).t, 'let tide = 3;');
});

test('a protected field gives neither its name nor its words', () => {
  const field = { is: 'field', type: 'password', 'aria-label': 'Bank' };
  const said = JSON.parse(hand(e => e('input', field)).slice(2));
  assert.deepEqual([said.l, said.t, said.p], ['Protected field', '', true]);
});
