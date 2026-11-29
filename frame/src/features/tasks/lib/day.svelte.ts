import { everyWhileVisible } from "$shared/lib/visible-interval";
import { dayKey } from "./calendar";

/** The local calendar day, shared by every task surface: one timer, so two
 *  surfaces never disagree about when today ends and a hidden one pays nothing. */
let current = $state(dayKey());
let stop: (() => void) | undefined;
let watchers = 0;

export function today(): string {
  return current;
}

/** Keeps the day current while a surface shows it. */
export function watchToday(): () => void {
  const now = dayKey();
  if (now !== current) current = now;
  watchers += 1;
  stop ??= everyWhileVisible(60_000, () => {
    const now = dayKey();
    if (now !== current) current = now;
  });
  return () => {
    watchers -= 1;
    if (watchers > 0 || stop === undefined) return;
    stop();
    stop = undefined;
  };
}
