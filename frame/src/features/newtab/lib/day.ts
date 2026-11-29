import * as m from "$shared/i18n/messages";

/** What the system can truly say about the day. Stage 3 brings decisions and
 *  results from the Inbox, stage 5 merges; until then nothing is said. */
export type DayFacts = { decisions?: number; results?: number; merged?: number };
export type DayFact = keyof DayFacts;
export type DayPart = { fact: DayFact; text: string };

const ORDER: readonly DayFact[] = ["decisions", "results", "merged"];
const WORDS: Record<DayFact, (count: number) => string> = {
  decisions: (count) =>
    count === 1 ? m.newtab_day_decisions_one() : m.newtab_day_decisions({ count }),
  results: (count) => (count === 1 ? m.newtab_day_results_one() : m.newtab_day_results({ count })),
  merged: (count) => (count === 1 ? m.newtab_day_merged_one() : m.newtab_day_merged({ count })),
};
const counted = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0;

/** Each fact worth a word, in a fixed order; nothing when there is nothing true to say. */
export function dayParts(facts: Readonly<DayFacts> | null | undefined): DayPart[] {
  if (!facts) return [];
  const parts: DayPart[] = [];
  for (const fact of ORDER) {
    const count = facts[fact];
    if (counted(count)) parts.push({ fact, text: WORDS[fact](count) });
  }
  return parts;
}
