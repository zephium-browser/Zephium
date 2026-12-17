import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { deepStrictEqual } from "node:assert";
import { parse, tokenizer } from "acorn";

const assets = new URL("../crates/zephium-agentic/assets/", import.meta.url);
const source = readFileSync(new URL("semantic-record-media-v1.js", assets), "utf8") + readFileSync(new URL("semantic-pixel-privacy-v1.js", assets), "utf8") + readFileSync(new URL("semantic-runtime-v1.js", assets), "utf8");
let end = 0;
let compact = "";
let previous = "";
// Preserve every original newline for ASI. Token boundaries are conservative;
// full parsed AST equality below is mandatory before any output is written.
const word = (c) => /[\w$]/u.test(c);
const operator = (c) => /[+\-*%=&|^<>!?/]/u.test(c);
const needsSpace = (left, right) => {
  const a = left.at(-1) || "", b = right[0] || "";
  return (word(a) && word(b)) || (operator(a) && operator(b))
    || (a === "/" && word(b)) || (/[0-9.]/u.test(a) && b === ".")
    || (a === "." && /[0-9.]/u.test(b));
};
for (const token of tokenizer(source, { ecmaVersion: "latest" })) {
  const gap = source.slice(end, token.start);
  const raw = source.slice(token.start, token.end);
  compact += /\r|\n/.test(gap) ? "\n"
    : gap.length && needsSpace(previous, raw) ? " " : "";
  compact += raw;
  previous = raw;
  end = token.end;
}
compact += "\n";
const ast = (text) => JSON.parse(JSON.stringify(
  parse(text, { ecmaVersion: "latest" }),
  (key, value) => ["start", "end"].includes(key) ? undefined : value,
));
deepStrictEqual(ast(compact), ast(source));
const hash = (text) => createHash("sha256").update(text).digest("hex");
const manifest = `${JSON.stringify({ source: hash(source), compact: hash(compact) })}\n`;
for (const [name, text] of [
  ["semantic-runtime-cdp-v1.js", compact],
  ["semantic-runtime-cdp-v1.json", manifest],
]) {
  const path = new URL(name, assets);
  if (process.argv.slice(2).length === 0) writeFileSync(path, text);
  else if (process.argv.length === 3 && process.argv[2] === "--check") {
    deepStrictEqual(readFileSync(path, "utf8"), text);
  } else throw new Error("Expected no arguments or --check");
}
