import type {
  HeldDeskReasonV1,
  HeldDeskV1,
  WorkEnvironmentSummary,
  WorkFailureV1,
} from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";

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
  archived?: boolean;
};

const millis = (text: string) => {
  const value = Number(text);
  return Number.isSafeInteger(value) && value >= 0 ? value : 0;
};

const line = (text: string | null | undefined) => {
  const trimmed = text?.replace(/[\s\p{Cc}]+/gu, " ").trim();
  return trimmed ? trimmed : null;
};

export function card(summary: WorkEnvironmentSummary, selected: string | null): DeskCard {
  const title = line(summary.title);
  return {
    id: summary.id,
    revision: summary.revision,
    name: title ?? line(summary.name) ?? line(summary.requests[0]),
    titled: title !== null,
    requests: summary.requests,
    searches: summary.searches,
    pages: summary.pages,
    unreadable: summary.unreadable ?? 0,
    empty: summary.empty,
    used: Math.max(millis(summary.opened_ms), millis(summary.touched_ms)),
    front: summary.id === selected,
    ...(summary.lifecycle === "archived" ? { archived: true } : {}),
  };
}

/** The desk in front first, then the rest by when they were last used. */
export function cards(
  list: readonly WorkEnvironmentSummary[],
  selected: string | null,
): DeskCard[] {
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

export type DeskRefusal =
  "running" | "changed" | "busy" | "gone" | "full" | "invalid" | "corrupt" | "unknown";

export function refusal(error: WorkFailureV1): DeskRefusal {
  switch (error) {
    case "running":
      return "running";
    case "conflict":
    case "review_required":
      return "changed";
    case "not_found":
      return "gone";
    case "capacity":
      return "full";
    case "invalid":
      return "invalid";
    case "corrupt_run":
      return "corrupt";
    case "outcome_unknown":
      return "unknown";
    case "profile_unavailable":
    case "unavailable":
    case "shutdown":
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

/** A desk's name; one never named is called after its area where that is known, else "Desk". */
export const deskLabel = (desk: Pick<DeskCard, "name"> | null, area?: string | null) =>
  desk?.name ?? (area?.trim() || m.desk_name());

/** Keeps the order desks were last shown in: gone ones leave, new ones come in at the top. */
export function stableOrder(previous: readonly string[], ids: readonly string[]): string[] {
  if (previous.length === 0) return [...ids];
  const present = new Set(ids);
  const known = new Set(previous);
  const kept = previous.filter((id) => present.has(id));
  const fresh = ids.filter((id) => !known.has(id));
  const next = [...fresh, ...kept];
  return next.length === previous.length && next.every((id, at) => id === previous[at])
    ? (previous as string[])
    : next;
}
