import { describe, expect, it } from "vitest";
import {
  contrastOf,
  decodeShare,
  encodeShare,
  isDefaultTheme,
  onAccent,
  parseTheme,
  preset,
  presets,
  resolveTheme,
  serializeTheme,
} from "../palette";

const nord = resolveTheme("nord", "").spec;

describe("theme storage", () => {
  it("names every preset once, Zephium first", () => {
    expect(presets[0]!.id).toBe("zephium");
    expect(new Set(presets.map((entry) => entry.id)).size).toBe(presets.length);
  });

  it("round-trips a custom theme and refuses anything core would refuse", () => {
    expect(parseTheme(serializeTheme(nord))).toEqual(nord);
    const text = serializeTheme(nord);
    for (const invalid of [
      text.replace("#eceff4", "#ECEFF4"),
      text.replace("#eceff4", "#eceff"),
      text.replace(/}$/, ',"contrast":50}'),
      text.replace('"from":"nord"', '"from":"custom"'),
      text.replace("}", ',"css":"x"}'),
      "[]",
      "",
      text + " ".repeat(400),
    ])
      expect(parseTheme(invalid)).toBeNull();
  });

  it("takes a null origin as no origin, as core does", () => {
    const nulled = JSON.stringify({ light: nord.light, dark: nord.dark, from: null });
    expect(parseTheme(nulled)).toEqual({ light: nord.light, dark: nord.dark });
    expect(parseTheme(nulled.replace("null", '"custom"'))).toBeNull();
  });

  it("takes a null origin as no origin, as core does", () => {
    const nulled = JSON.stringify({ light: nord.light, dark: nord.dark, from: null });
    expect(parseTheme(nulled)).toEqual({ light: nord.light, dark: nord.dark });
    expect(parseTheme(nulled.replace("null", '"custom"'))).toBeNull();
  });

  it("resolves a broken or unknown choice to Zephium", () => {
    expect(resolveTheme("custom", "{").id).toBe("zephium");
    expect(resolveTheme("monokai", "").id).toBe("zephium");
    expect(resolveTheme("custom", serializeTheme(nord))).toMatchObject({ custom: true });
  });

  it("decides the graphite default as core resolves it", () => {
    const zephium = serializeTheme({
      light: preset("zephium")!.light,
      dark: preset("zephium")!.dark,
    });
    expect(isDefaultTheme("zephium", "", 50, false)).toBe(true);
    expect(isDefaultTheme("zephium", "", 70, false)).toBe(false);
    expect(isDefaultTheme("zephium", "", 50, true)).toBe(false);
    expect(isDefaultTheme("nord", "", 50, false)).toBe(false);
    expect(isDefaultTheme("monokai", "", 70, false)).toBe(true);
    expect(isDefaultTheme("custom", zephium, 50, false)).toBe(false);
    expect(isDefaultTheme("custom", "{", 70, false)).toBe(true);
  });

  it("shares a theme as one pasteable string", () => {
    const shared = encodeShare({ spec: nord, contrast: 64 });
    expect(shared).toMatch(/^zephium-theme:v1:[A-Za-z0-9_-]+$/);
    expect(decodeShare(`  ${shared}\n`)).toEqual({ spec: nord, contrast: 64 });
    const share = (body: string) => `zephium-theme:v1:${btoa(body)}`;
    expect(decodeShare(share(serializeTheme(nord)))).toBeNull();
    for (const contrast of ["101", "6.5", '"50"'])
      expect(
        decodeShare(share(serializeTheme(nord).replace(/}$/, `,"contrast":${contrast}}`))),
      ).toBeNull();
    for (const invalid of ["", "zephium-theme:v1:", "zephium-theme:v2:abc", shared + "!"])
      expect(decodeShare(invalid)).toBeNull();
    expect(decodeShare(`zephium-theme:v1:${btoa('{"light":1}')}`)).toBeNull();
  });

  it("reads a stored contrast strictly", () => {
    expect(contrastOf("0")).toBe(0);
    expect(contrastOf("100")).toBe(100);
    for (const text of ["", "101", "050", "5.5", "-1"]) expect(contrastOf(text)).toBe(50);
  });

  it("sets ink on an accent that reads against it", () => {
    expect(onAccent("#0969da")).toBe("#ffffff");
    expect(onAccent(preset("nord")!.dark.accent)).not.toBe("#ffffff");
  });
});
