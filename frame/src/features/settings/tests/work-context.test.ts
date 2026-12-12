import { expect, test, vi } from "vitest";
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
  vi.stubEnv("TZ", "UTC");
  try {
    const now = Date.UTC(2026, 8, 28, 12);
    expect(sinceLabel(String(now - 3_600_000), now)).toBe("today");
    expect(sinceLabel(String(now - 86_400_000), now)).toBe("yesterday");
    expect(sinceLabel(String(now - 3 * 86_400_000), now)).toBe("3 days ago");
    expect(sinceLabel(String(Date.UTC(2026, 7, 19)), now)).toBe("Aug 19");
    expect(sinceLabel(null, now)).toBe("");
  } finally {
    vi.unstubAllEnvs();
  }
});

test("a day is the person's own, not UTC's", () => {
  vi.stubEnv("TZ", "America/New_York");
  try {
    // Both instants are on March 1 in New York; in UTC, now is already March 2.
    const now = Date.parse("2026-03-02T04:30:00Z");
    const at = Date.parse("2026-03-01T05:30:00Z");
    expect(sinceLabel(String(at), now)).toBe("today");
    expect(sinceLabel(String(at - 86_400_000), now)).toBe("yesterday");
  } finally {
    vi.unstubAllEnvs();
  }
});
