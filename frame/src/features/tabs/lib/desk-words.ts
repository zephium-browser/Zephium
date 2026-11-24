import * as m from "$shared/i18n/messages";
import { since, type DeskCard, type DeskRefusal, type HeldWhy } from "$domain/desks";

/** What a desk is called: its name, else a quiet default. */
export const deskLabel = (desk: Pick<DeskCard, "name" | "empty"> | null) =>
  desk?.name ?? (desk?.empty ? m.desk_empty_name() : m.desk_name());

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

export const REFUSAL: Record<DeskRefusal, () => string> = {
  running: m.desk_refused_running,
  changed: m.desk_refused_changed,
  busy: m.desk_refused_busy,
  gone: m.desk_refused_gone,
  full: m.desk_refused_full,
  invalid: m.desk_refused_invalid,
};

export const HELD_WHY: Record<HeldWhy, () => string> = {
  space: m.desk_held_space,
  unreadable: m.desk_held_unreadable,
  claimed: m.desk_held_claimed,
};
