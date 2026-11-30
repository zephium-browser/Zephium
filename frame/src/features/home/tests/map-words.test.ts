import { describe, expect, it } from "vitest";
import type { Destination, Fact, Glance } from "$domain/home";
import { glanceText, newestDate } from "../lib/map/words";

const glance = (published: string | null, facts: Fact[] = [], text: string | null = null) =>
  ({ published, facts, text }) as unknown as Glance;
const destination = (shape: Partial<Destination>) =>
  ({ glance: "reading", snippet: null, ...shape }) as unknown as Destination;

describe("a page's date", () => {
  it("is the newest it gives, published or updated", () => {
    const facts: Fact[] = [{ kind: "date", which: "updated", date: "2026-11-05" }];
    expect(newestDate(glance("2025-10-04", facts))).toBe("2026-11-05");
    expect(newestDate(glance("2026-12-01", facts))).toBe("2026-12-01");
  });

  it("never takes when an event starts", () => {
    const facts: Fact[] = [{ kind: "date", which: "starts", date: "2027-01-01" }];
    expect(newestDate(glance("2026-01-01", facts))).toBe("2026-01-01");
    expect(newestDate(glance(null, facts))).toBeNull();
  });

  it("is nothing before the page is read", () => {
    expect(newestDate(null)).toBeNull();
  });
});

describe("a card's paragraph", () => {
  it("is the page's own words when the reading kept them", () => {
    expect(glanceText(destination({ glance: glance(null, [], " Fresh beans. ") }))).toBe(
      "Fresh beans.",
    );
  });

  it("is nothing when the reading kept none, rather than the results' snippet", () => {
    const read = destination({ glance: glance(null, [], null), snippet: "Sponsored words" });
    expect(glanceText(read)).toBeNull();
    expect(glanceText(destination({ glance: glance(null, [], "   ") }))).toBeNull();
  });

  it("falls back to the results' words until the page is read or when it cannot be", () => {
    expect(glanceText(destination({ snippet: "From the results" }))).toBe("From the results");
    const failed = destination({
      glance: { failed: "refused" } as unknown as Destination["glance"],
      snippet: "Still here",
    });
    expect(glanceText(failed)).toBe("Still here");
  });
});
