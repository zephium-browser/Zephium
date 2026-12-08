import * as m from "$shared/i18n/messages";
import { since, type DeskCard, type HeldWhy } from "$domain/desks";

const searches = (count: number) =>
  count === 1 ? m.desk_searches_one() : m.desk_searches({ count });
const pages = (count: number) => (count === 1 ? m.desk_pages_one() : m.desk_pages({ count }));

/** What is on a desk, in a few words. */
export function deskCounts(desk: DeskCard): string {
  if (desk.empty || (desk.searches === 0 && desk.pages === 0)) return m.desk_nothing();
  return [desk.searches ? searches(desk.searches) : null, desk.pages ? pages(desk.pages) : null]
    .filter(Boolean)
    .join(" · ");
}

/** When a desk was last used, as the person's language says it. */
export function deskWhen(desk: DeskCard, now = Date.now()): string {
  const { value, unit } = since(desk.used, now);
  if (unit === "month" || unit === "year") {
    const sameYear = new Date(desk.used).getFullYear() === new Date(now).getFullYear();
    return new Intl.DateTimeFormat(undefined, {
      day: "numeric",
      month: "short",
      year: sameYear ? undefined : "numeric",
    }).format(desk.used);
  }
  return new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "narrow" }).format(
    -value,
    unit,
  );
}

/** What deleting a desk takes with it. */
export function deskGoes(desk: DeskCard, unreadable: number): string {
  const kept =
    desk.pages === 1 ? m.desk_delete_kept_one() : m.desk_delete_kept({ count: desk.pages });
  const goes =
    desk.searches || desk.pages
      ? m.desk_delete_goes({ searches: searches(desk.searches), pages: kept })
      : m.desk_delete_bare();
  return [goes, unreadable > 0 ? m.desk_delete_unreadable() : null, m.desk_delete_final()]
    .filter(Boolean)
    .join(" ");
}

export const HELD_WHY: Record<HeldWhy, () => string> = {
  space: m.desk_held_space,
  unreadable: m.desk_held_unreadable,
  claimed: m.desk_held_claimed,
};

/** How long ago, as short as a list's edge allows: "now", "5m", "2h", "3d", then a date. */
export function shortSince(at: number, now = Date.now()): string {
  const { value, unit } = since(at, now);
  if (unit === "minute" && value < 1) return m.left_just_now();
  if (unit === "month" || unit === "year") {
    const sameYear = new Date(at).getFullYear() === new Date(now).getFullYear();
    return new Intl.DateTimeFormat(undefined, {
      day: "numeric",
      month: "short",
      year: sameYear ? undefined : "numeric",
    }).format(at);
  }
  return new Intl.NumberFormat(undefined, {
    style: "unit",
    unit,
    unitDisplay: "narrow",
  }).format(value);
}

/** What an agent is doing, in words: "Needs you", "Working 2m". */
export function workingWords(waiting: boolean, began: number | null, now = Date.now()): string {
  if (waiting) return m.shell_desk_needs_you();
  if (began === null || now - began < 60_000) return m.shell_desk_working();
  const { value, unit } = since(began, now);
  const time = new Intl.NumberFormat(undefined, {
    style: "unit",
    unit: unit === "month" || unit === "year" ? "day" : unit,
    unitDisplay: "narrow",
  }).format(unit === "month" || unit === "year" ? Math.floor((now - began) / 86_400_000) : value);
  return m.left_working_for({ time });
}
