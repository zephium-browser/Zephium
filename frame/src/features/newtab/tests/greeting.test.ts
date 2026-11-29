import { expect, it } from "vitest";
import { dateLine, greetingFor, namedGreeting } from "../lib/greeting";

const at = (hour: number) => new Date(2026, 10, 29, hour, 30);

it.each([
  [2, "Working late"],
  [8, "Good morning"],
  [14, "Good afternoon"],
  [20, "Good evening"],
])("greets at %i:30 with %s", (hour, words) => {
  expect(greetingFor(at(hour))).toBe(words);
});

it("greets only someone with a name, by their first name", () => {
  expect(namedGreeting(at(20), "  Ana Lopes ")).toBe("Good evening, Ana");
  expect(namedGreeting(at(20), "")).toBeNull();
  expect(namedGreeting(at(20), "   ")).toBeNull();
  expect(namedGreeting(at(20), null)).toBeNull();
  expect(namedGreeting(at(20), undefined)).toBeNull();
});

it("leads the date line with the greeting when there is one", () => {
  expect(dateLine("Sunday, 29 November", null)).toBe("Sunday, 29 November");
  expect(dateLine("Sunday, 29 November", "Good evening, Ana")).toBe(
    "Good evening, Ana · Sunday, 29 November",
  );
});
