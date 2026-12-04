import { expect, test } from "vitest";
import type { TriggerV1 } from "$shared/ipc/bindings";
import { moment, nextRun, nextWords, reachWords, summaryWords, triggerWords } from "../lib/words";
import { TEMPLATES, proposalOf } from "../lib/templates";

const at = (hour: number, minute: number, weekdays: number[]): TriggerV1 => ({
  kind: "schedule",
  hour,
  minute,
  weekdays,
});
// Monday 30 November 2026, 10:00 in the person's own time.
const now = new Date(2026, 10, 30, 10, 0);

test("a trigger reads as one plain sentence", () => {
  expect(triggerWords(at(9, 0, [1]))).toMatch(/^Every Monday at 9:00/);
  expect(triggerWords(at(9, 0, []))).toMatch(/^Every day at 9:00/);
  expect(triggerWords(at(8, 30, [5, 4, 3, 2, 1]))).toMatch(/^Weekdays at 8:30/);
  expect(triggerWords(at(10, 0, [7, 6]))).toMatch(/^Weekends at 10:00/);
  expect(triggerWords(at(7, 5, [3, 1]))).toMatch(/^Mon and Wed at 7:05/);
  expect(
    triggerWords({
      kind: "page_change",
      url: "https://www.stripe.com/x",
      selector: null,
      threshold: 0,
    }),
  ).toBe("When stripe.com changes");
});

test("the next run is the first matching day after now, Monday counted as 1", () => {
  expect(nextRun(at(9, 0, [1]), now)).toEqual(new Date(2026, 11, 7, 9, 0));
  expect(nextRun(at(11, 0, [1]), now)).toEqual(new Date(2026, 10, 30, 11, 0));
  expect(nextRun(at(9, 0, [7]), now)).toEqual(new Date(2026, 11, 6, 9, 0));
  expect(nextRun({ kind: "task_due", task: "t" }, now)).toBeNull();
  expect(nextWords(at(9, 0, [2]), "on", now)).toMatch(/^Next Tomorrow 9:00/);
  expect(nextWords(at(9, 0, [1]), "paused", now)).toBe("Paused");
  // Rust's scheduler wins once a list has said, including that nothing is due.
  expect(nextWords(at(9, 0, [2]), "on", now, new Date(2026, 11, 1, 7, 15).getTime())).toMatch(
    /^Next Tomorrow 7:15/,
  );
  expect(nextWords(at(9, 0, [2]), "on", now, null)).toBe("On");
  expect(
    nextWords(
      { kind: "page_change", url: "https://a.io", selector: null, threshold: 0 },
      "on",
      now,
    ),
  ).toBe("Checks every 15 min");
});

test("moments are told relative to today", () => {
  expect(moment(new Date(2026, 10, 30, 9, 15), now)).toMatch(/^Today 9:15/);
  expect(moment(new Date(2026, 10, 29, 9, 15), now)).toMatch(/^Yesterday 9:15/);
  expect(moment(new Date(2026, 11, 3, 9, 15), now)).toMatch(/^Thu 9:15/);
  expect(moment(new Date(2025, 0, 2, 9, 15), now)).toMatch(/2025/);
});

test("what it can do names reads and always asks before sending", () => {
  const page: TriggerV1 = {
    kind: "page_change",
    url: "https://stripe.com/pricing",
    selector: null,
    threshold: 0,
  };
  expect(reachWords(page, [])).toEqual([
    "Reads stripe.com without your sign-in.",
    "Asks before sending anything.",
  ]);
  expect(
    reachWords(at(9, 0, []), [{ origin: "https://mail.google.com", scope: "signed_in_read" }]),
  ).toEqual(["Reads mail.google.com with your sign-in.", "Asks before sending anything."]);
  expect(reachWords(at(9, 0, []), [])[0]).toBe("Reads public pages without your sign-in.");
});

test("a run's summary is one line, and a refusal is said in words", () => {
  expect(summaryWords({ kind: "output", excerpt: "  Pro\n now $25 " })).toBe("Pro now $25");
  expect(summaryWords({ kind: "output", excerpt: "  " })).toBe("Something changed");
  expect(summaryWords({ kind: "refused", reason: "robots_denied" })).toBe(
    "The site asks not to be read automatically.",
  );
});

test("every template becomes a proposal without a model, asking for nothing", () => {
  for (const template of TEMPLATES) {
    const proposal = proposalOf(template);
    expect(proposal.recipe.instruction.length).toBeGreaterThan(0);
    expect(proposal.grants).toEqual([]);
    expect(triggerWords(proposal.trigger.trigger)).not.toBe("");
  }
});
