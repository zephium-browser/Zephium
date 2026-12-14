import { expect, test } from "vitest";
import { localizeMessage } from "./i18n-locales";

test("the dictionary wraps the exported return, leaving the English helper alone", () => {
  const helper = 'const en_label = () => {\n  return "Label"\n};';
  const code = [
    helper,
    "export const label = ((inputs = {}, options = {}) => {",
    "  getLocale()",
    "  return en_label(inputs)",
    "});",
  ].join("\n");
  const result = localizeMessage(code, "label", 0);
  expect(result).toContain(helper);
  expect(result).toContain("getLocale()\n  return translated(0, inputs) ?? en_label(inputs)");
});

test("inlined English uses the message's own input parameter", () => {
  const code = [
    "export const close = /** @type {((inputs: Inputs) => string)} */ ((i, options = {}) => {",
    "  getLocale()",
    '  return /** @type {LocalizedString} */ ("Close " + i?.title)',
    "});",
  ].join("\r\n");
  expect(localizeMessage(code, "close", 12)).toContain(
    'return translated(12, i) ?? /** @type {LocalizedString} */ ("Close " + i?.title)',
  );
});

test("an unknown compiler output cannot silently ship English for every language", () => {
  expect(() => localizeMessage('export const label = () => "Label"', "label", 2)).toThrow(/label/u);
});
