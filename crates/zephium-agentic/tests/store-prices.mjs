import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../assets/semantic-runtime-v1.js", import.meta.url), "utf8");
const rules = source.slice(source.indexOf("  function moneyAmount("), source.indexOf("  function isShownPrice("));
const currency = source.match(/const CURRENCY_TEXT = .+?;/u)[0];
const readPrice = runInNewContext(currency + rules + "\nshownMoneyText", {
  FIGURE_TEXT: /\d/u,
  nodeType: node => node.type,
  tagName: node => node.tag,
  attribute: (node, key) => node.attrs[key] ?? null,
  has: (node, key) => Object.hasOwn(node.attrs, key),
  explicitRole: () => null,
  styleIsVisible: node => node.attrs.display !== "none",
  elementRect: node => node.attrs.class === "a-offscreen" ? {width: 1, height: 1} : {width: 80, height: 20},
  childNodes: node => node.children,
  listLength: list => list.length,
  listItem: (list, i) => list[i],
  read: (key, node) => node[key],
  characterDataGetter: "text",
  nodeParentGetter: "parent",
  apply: Reflect.apply,
  getComputedStyleFixed: node => ({textDecorationLine: node.attrs.decoration}),
});

function element(tag, attrs, ...items) {
  const node = {tag, attrs, type: 1, children: []};
  for (const item of items) {
    const child = typeof item === "string" ? {type: 3, text: item} : item;
    child.parent = node;
    node.children.push(child);
  }
  return node;
}
const span = (cls, ...items) => element("span", {class: cls}, ...items);
function price(full, whole, cents, decimal = "") {
  const parts = [span("a-price-symbol", "$"), "\n  ", span("a-price-whole", whole,
    ...(decimal ? [element("span", {class: "a-price-decimal", display: "none"}, decimal)] : [])),
    "\n  ", span("a-price-fraction", cents)];
  return span("a-price", ...(full ? [span("a-offscreen", full)] : []), element("span", {"aria-hidden": "true"}, ...parts));
}

const current = price("$49.95", "49", "95", ".");
const list = price("$79.00", "79", "00");
element("li", {}, element("s", {}, list), current);
assert.equal(readPrice(current), "$49.95");
assert.equal(readPrice(list), "Earlier price: $79.00");

const buyBox = element("div", {id: "buybox"}, price("$19,99", "19", "99"));
assert.equal(readPrice(buyBox), null);
assert.equal(readPrice(buyBox.children[0]), "$19,99");
assert.equal(readPrice(price(null, "19", "99")), "$19.99");
assert.equal(readPrice(price("$999.99", "19", "99")), "$19.99");
assert.equal(readPrice(span("", "$", span("", "19"), span("", "99"))), null);
assert.equal(readPrice(span("a-price", span("a-offscreen", "$19.99"))), null);
