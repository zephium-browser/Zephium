import { afterEach, describe, expect, it } from "vitest";
import { setTranslations, translated } from "../translations";

afterEach(() => setTranslations(null));

describe("translated", () => {
  it("returns nothing while no dictionary is loaded, so English shows", () => {
    expect(translated(0)).toBeUndefined();
  });

  it("returns the loaded string at its index", () => {
    setTranslations(["Apri", null, "Chiudi"]);
    expect(translated(0)).toBe("Apri");
    expect(translated(2)).toBe("Chiudi");
  });

  it("returns nothing for a missing entry, so that message falls back", () => {
    setTranslations(["Apri", null]);
    expect(translated(1)).toBeUndefined();
    expect(translated(9)).toBeUndefined();
  });

  it("fills named placeholders and blanks the ones not supplied", () => {
    setTranslations(["Ciao {name}, hai {count} schede aperte"]);
    expect(translated(0, { name: "Yuri", count: 3 })).toBe("Ciao Yuri, hai 3 schede aperte");
    expect(translated(0, { name: "Yuri" })).toBe("Ciao Yuri, hai  schede aperte");
    expect(translated(0)).toBe("Ciao , hai  schede aperte");
  });
});
