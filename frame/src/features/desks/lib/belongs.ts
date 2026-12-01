import type { DeskCard } from "$domain/desks";

/*
 * The threads lane's local check, word for word (zephium-core threads.rs
 * `follows_topic`): a search follows what came before when it shares at
 * least half of the distinct words both hold. Nothing leaves the machine.
 */

const STOP = new Set(["a", "an", "and", "for", "of", "the", "to", "what", "is"]);
const MAX_BYTES = 16 * 1024;

function tokens(query: string): Set<string> {
  if (query.length > MAX_BYTES || /[\p{Cc}]/u.test(query.replace(/\s/gu, ""))) return new Set();
  return new Set(
    query
      .split(/[^\p{L}\p{N}]+/u)
      .filter(Boolean)
      .slice(0, 64)
      .map((word) => word.toLowerCase())
      .filter((word) => !STOP.has(word)),
  );
}

export function followsTopic(query: string, recent: readonly string[]): boolean {
  const asked = tokens(query);
  if (asked.size === 0) return false;
  return recent.slice(0, 9).some((text) => {
    const other = tokens(text);
    let shared = 0;
    for (const word of asked) if (other.has(word)) shared++;
    return shared > 0 && shared * 2 >= asked.size + other.size - shared;
  });
}

/**
 * The one other desk a new search clearly belongs to: it follows that desk's
 * own requests or name, and no other desk's. Never the desk in front, never
 * an archived one.
 */
export function belongsTo(
  query: string,
  desks: readonly DeskCard[],
  front: string | null,
): DeskCard | null {
  const found = desks.filter(
    (desk) =>
      desk.id !== front &&
      !desk.archived &&
      followsTopic(query, [...(desk.titled && desk.name ? [desk.name] : []), ...desk.requests]),
  );
  return found.length === 1 ? found[0]! : null;
}
