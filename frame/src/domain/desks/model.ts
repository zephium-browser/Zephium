import type { WorkFailureV1 } from "$shared/ipc/bindings";
import type { DeskSummaryV1, HeldDeskReasonV1, HeldDeskV1 } from "$shared/ipc/desk-contract";

/** A desk as the left side lists it. */
export type DeskCard = {
  id: string;
  revision: string;
  /** Its own title, else what its first request was called; null when it has neither. */
  name: string | null;
  /** The person named it. */
  titled: boolean;
  /** Every request on it, first one first, for finding it by words. */
  requests: readonly string[];
  searches: number;
  pages: number;
  unreadable: number;
  empty: boolean;
  /** When it was last opened or worked in, epoch milliseconds. */
  used: number;
  /** The desk in front. */
  front: boolean;
};

const millis = (text: string) => {
  const value = Number(text);
  return Number.isSafeInteger(value) && value >= 0 ? value : 0;
};

const line = (text: string | null | undefined) => {
  const trimmed = text?.replace(/\s+/gu, " ").trim();
  return trimmed ? trimmed : null;
};

export function card(summary: DeskSummaryV1, selected: string | null): DeskCard {
  const title = line(summary.title);
  return {
    id: summary.id,
    revision: summary.revision,
    name: title ?? line(summary.name) ?? line(summary.requests[0]),
    titled: title !== null,
    requests: summary.requests,
    searches: summary.searches,
    pages: summary.pages,
    unreadable: summary.unreadable,
    empty: summary.empty,
    used: Math.max(millis(summary.opened_ms), millis(summary.touched_ms)),
    front: summary.id === selected,
  };
}

/** The desk in front first, then the rest by when they were last used. */
export function cards(list: readonly DeskSummaryV1[], selected: string | null): DeskCard[] {
  const seen = new Set<string>();
  return list
    .filter((one) => !seen.has(one.id) && seen.add(one.id))
    .map((one) => card(one, selected))
    .sort((a, b) => Number(b.front) - Number(a.front) || b.used - a.used || (a.id < b.id ? -1 : 1));
}

const fold = (text: string) => text.toLocaleLowerCase().normalize("NFKD").replace(/\p{M}/gu, "");

/** Desks whose name or requests hold every word asked, in the order given. */
export function matching(list: readonly DeskCard[], query: string): DeskCard[] {
  const words = fold(query).split(/\s+/u).filter(Boolean);
  if (words.length === 0) return [...list];
  return list.filter((one) => {
    const said = fold([one.name ?? "", ...one.requests].join("\n"));
    return words.every((word) => said.includes(word));
  });
}

/** Stored matches first, in the store's rank, then local ones it did not name. */
export function merged(local: readonly DeskCard[], found: readonly DeskCard[]): DeskCard[] {
  const named = new Set(found.map((one) => one.id));
  return [...found, ...local.filter((one) => !named.has(one.id))];
}

/**
 * Why a desk request was not carried out, in the words the person is given.
 * The store reports running work and a stale confirmation both as a
 * conflict: before a confirmation exists only running work can refuse.
 */
export type DeskRefusal = "running" | "changed" | "busy" | "gone" | "full" | "invalid";

export function refusal(error: WorkFailureV1, confirmed = true): DeskRefusal {
  switch (error) {
    case "conflict":
    case "review_required":
      return confirmed ? "changed" : "running";
    case "not_found":
      return "gone";
    case "capacity":
      return "full";
    case "invalid":
      return "invalid";
    default:
      return "busy";
  }
}

/** Why a desk was set apart, in the words the person is given. */
export type HeldWhy = "space" | "unreadable" | "claimed";

export function heldWhy(reason: HeldDeskReasonV1): HeldWhy {
  if (reason === "missing_space") return "space";
  if (reason === "ownership_conflict") return "claimed";
  return "unreadable";
}

/** Only a desk that can be read whole can be brought into a Space. */
export const movable = (held: HeldDeskV1) =>
  held.id !== null && heldWhy(held.reason) !== "unreadable";

/** How long ago, in the largest unit that is at least one. */
export function since(
  used: number,
  now: number,
): { value: number; unit: Intl.RelativeTimeFormatUnit } {
  const minutes = Math.max(0, Math.floor((now - used) / 60_000));
  if (minutes < 60) return { value: minutes, unit: "minute" };
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return { value: hours, unit: "hour" };
  const days = Math.floor(hours / 24);
  if (days < 7) return { value: days, unit: "day" };
  if (days < 30) return { value: Math.floor(days / 7), unit: "week" };
  if (days < 365) return { value: Math.floor(days / 30), unit: "month" };
  return { value: Math.floor(days / 365), unit: "year" };
}

/**
 * Whether an open tab is listed under the Desk row: a page of the desk in
 * front, a page on no desk, or the page in front whatever desk it is on.
 */
export function listed(
  tab: string,
  desk: ReadonlyMap<string, string>,
  selected: string | null,
  active: string | null,
): boolean {
  const on = desk.get(tab);
  return on === undefined || selected === null || on === selected || tab === active;
}
