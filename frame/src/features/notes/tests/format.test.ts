import { expect, test, vi } from "vitest";
import { applyLanguage } from "$shared/lib/locale.svelte";
import { edited, noteCount, rowDate, sectionLabel } from "../lib/format";

test("the open note and list follow language changes without losing regional dates", async () => {
  vi.stubGlobal("document", { documentElement: {} });
  vi.stubGlobal("navigator", { language: "en-GB" });
  const now = new Date(2026, 8, 28, 12).getTime();
  const older = new Date(2026, 7, 19, 12).getTime();
  const august = { kind: "calendar", month: 7, year: 2026 } as const;
  try {
    expect(rowDate(older, now)).toBe("19 Aug");
    expect(sectionLabel(august, now)).toBe("August");
    expect(noteCount(0)).toBe("0 notes");

    await applyLanguage("fr");
    expect(edited(now - 180_000, now)).toBe("Modifiée il y a 3 minutes");
    expect(sectionLabel(august, now)).toBe("août");
    expect(noteCount(0)).toBe("0 note");

    await applyLanguage("en");
    expect(edited(now - 180_000, now)).toBe("Edited 3 minutes ago");
    expect(rowDate(older, now)).toBe("19 Aug");
    expect(noteCount(0)).toBe("0 notes");
  } finally {
    await applyLanguage("en");
    vi.unstubAllGlobals();
  }
});
