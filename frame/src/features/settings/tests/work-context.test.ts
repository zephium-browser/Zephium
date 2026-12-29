import { expect, test, vi } from "vitest";
import { applyLanguage } from "$shared/lib/locale.svelte";
import { parseSkill, renderSkill, sinceLabel, skillName, skillTitle } from "../lib/work-context";

test("a skill's text splits into fields and renders back the way Rust reads it", () => {
  const text =
    '﻿---\nname: weekly-review\ndescription: "Review my week."\ntools: [search_notes, list_tabs]\nrole: light\nunknown: kept out\n---\n\n# Weekly review\n- Read my notes.\n';
  const fields = parseSkill(text);
  expect(fields).toEqual({
    name: "weekly-review",
    description: "Review my week.",
    tools: "search_notes, list_tabs",
    role: "light",
    body: "# Weekly review\n- Read my notes.",
  });
  expect(renderSkill(fields)).toBe(
    "---\nname: weekly-review\ndescription: Review my week.\ntools: [search_notes, list_tabs]\nrole: light\n---\n\n# Weekly review\n- Read my notes.\n",
  );
  expect(parseSkill("no frontmatter").body).toBe("no frontmatter");
});

test("names read as titles and titles become names", () => {
  expect(skillTitle("trip-planning")).toBe("Trip planning");
  expect(skillName("  Friday review: Zażółć!  ")).toBe("friday-review-zazolc");
  expect(skillName("x".repeat(60))).toHaveLength(40);
});

test("times read the way people say them", () => {
  vi.stubGlobal("navigator", { language: "en-US" });
  try {
    const now = new Date(2026, 8, 28, 12).getTime();
    expect(sinceLabel(String(now - 3_600_000), now)).toBe("today");
    expect(sinceLabel(String(now - 86_400_000), now)).toBe("yesterday");
    expect(sinceLabel(String(now - 3 * 86_400_000), now)).toBe("3 days ago");
    expect(sinceLabel(String(new Date(2026, 7, 19, 12).getTime()), now)).toBe("Aug 19");
    for (const invalid of [null, undefined, " ", "not a date", "1e100"]) {
      expect(sinceLabel(invalid, now)).toBe("");
    }
  } finally {
    vi.unstubAllGlobals();
  }
});

test("memory dates follow the language selected in settings", async () => {
  vi.stubGlobal("document", { documentElement: {} });
  vi.stubGlobal("navigator", { language: "en-GB" });
  const now = new Date(2026, 8, 28, 12).getTime();
  const older = String(new Date(2026, 7, 19, 12).getTime());
  try {
    expect(sinceLabel(older, now)).toBe("19 Aug");
    await applyLanguage("fr");
    expect(sinceLabel(String(now - 86_400_000), now)).toBe("hier");
    expect(sinceLabel(older, now)).toBe("19 août");
  } finally {
    await applyLanguage("en");
    vi.unstubAllGlobals();
  }
});

test("a day is the person's own, not UTC's", () => {
  const system = Intl.DateTimeFormat().resolvedOptions().timeZone;
  vi.stubEnv("TZ", "America/New_York");
  try {
    // Both instants are on March 1 in New York; in UTC, now is already March 2.
    const now = Date.parse("2026-03-02T04:30:00Z");
    const at = Date.parse("2026-03-01T05:30:00Z");
    expect(sinceLabel(String(at), now)).toBe("today");
    expect(sinceLabel(String(at - 86_400_000), now)).toBe("yesterday");
  } finally {
    // On Windows, deleting TZ leaves Node in the last zone it was set to.
    vi.stubEnv("TZ", system);
    vi.unstubAllEnvs();
  }
  expect(Intl.DateTimeFormat().resolvedOptions().timeZone).toBe(system);
});
