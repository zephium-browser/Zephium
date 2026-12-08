import { SvelteMap, SvelteSet } from "svelte/reactivity";
import {
  commands,
  type HomeReadingV1,
  type MapFailure,
  type MapGlance,
  type MapTarget,
  type WorkFailureV1,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { tabs } from "$domain/tabs";
import { admitMapsWith } from "./admit";
import { mapSearch } from "./admit-map";
import { mapFor, mapsArrived, run, watchScope, whenReleased, type Refused } from "./home.svelte";
import type { Picture, Refusal } from "./model";
import { admitReading, admitReadingImage, type Reading } from "./reading";

/*
 * What only maps need, fetched the first time native names destinations:
 * their admission, their quick look's readings and the ways they open.
 */

/** A destination's reading as the quick look draws it. */
export type ReadingState =
  | { state: "reading" }
  | { state: "read"; reading: Reading }
  | { state: "failed"; failure: Refusal };

/** Readings held beside the one in sight: what was read last for the pointer, and the one before. */
const HELD_READINGS = 2;
const readings = new SvelteMap<string, ReadingState>();
const readingOrder: string[] = [];
let pinnedReading: string | null = null;
const readingKey = (search: string, id: string) => `${search}/${id}`;

function heldReading(key: string) {
  const at = readingOrder.indexOf(key);
  if (at >= 0) readingOrder.splice(at, 1);
  readingOrder.push(key);
  const spare = readingOrder.filter((one) => one !== pinnedReading);
  while (spare.length > HELD_READINGS) {
    const gone = spare.shift()!;
    readingOrder.splice(readingOrder.indexOf(gone), 1);
    readings.delete(gone);
  }
}

const FAILURES: ReadonlySet<string> = new Set([
  "cancelled",
  "blocked",
  "challenge",
  "consent",
  "login_required",
  "rate_limited",
  "denied",
  "no_results",
  "unreadable",
  "unavailable",
  "timeout",
  "limit",
  "missing",
  "offline",
]);
const failureOf = (value: unknown): Refusal =>
  typeof value === "string" && FAILURES.has(value) ? (value as MapFailure) : "unreadable";

/** Why native would not read a destination, as the quick look says it. */
const readRefusal = (refusal: MapFailure | null): Refusal =>
  refusal === "missing" ? "gone" : refusal === "limit" ? "busy" : (refusal ?? "unavailable");

const glances = new SvelteMap<string, MapGlance>();
const pendingGlances = new SvelteSet<string>();

function keepGlance(key: string, value: MapGlance) {
  glances.delete(key);
  if (glances.size >= 48) glances.delete(glances.keys().next().value!);
  glances.set(key, value);
}

export async function glance(search: string, id: string) {
  const map = mapFor(search);
  const key = readingKey(map ?? "", id);
  if (!map || glances.has(key) || pendingGlances.has(key)) return;
  const current = watchScope();
  pendingGlances.add(key);
  try {
    const value = await commands.homeMapGlance(search, id);
    if (value && current() && mapFor(search) === map) keepGlance(key, value);
  } catch {
    // The result still has the engine's snippet.
  } finally {
    pendingGlances.delete(key);
  }
}

function received(event: HomeReadingV1) {
  if (!event || typeof event.search !== "string" || typeof event.id !== "string") return;
  const map = mapFor(event.search);
  if (!map || map !== event.map) return;
  const key = readingKey(map, event.id);
  if (!readings.has(key)) return;
  if (event.glance) keepGlance(key, event.glance);
  const reading = event.failure ? null : admitReading(event.reading);
  readings.set(
    key,
    reading
      ? { state: "read", reading }
      : { state: "failed", failure: event.failure ? failureOf(event.failure) : "unreadable" },
  );
}

/** A destination's reading, once asked for. */
export const reading = (search: string, id: string): ReadingState | null =>
  readings.get(readingKey(mapFor(search) ?? "", id)) ?? null;

let listening: Promise<() => void> | null = null;
function stopListening() {
  const held = listening;
  listening = null;
  void held?.then(
    (stop) => stop(),
    () => {},
  );
}
/** Reads the destination the person opened in Quick look. */
export async function read(search: string, id: string): Promise<void> {
  const map = mapFor(search);
  if (!map) return;
  if (!listening) {
    const held = events.homeMapReading.listen(({ payload }) => received(payload));
    listening = held;
    void held.catch(() => {
      if (listening === held) listening = null;
    });
  }
  const key = readingKey(map, id);
  pinnedReading = key;
  const held = readings.get(key);
  if (held && held.state !== "failed") return heldReading(key);
  if (typeof navigator !== "undefined" && navigator.onLine === false) {
    readings.set(key, { state: "failed", failure: "offline" });
    return heldReading(key);
  }
  readings.set(key, { state: "reading" });
  heldReading(key);
  try {
    const answer = await commands.homeMapRead(search, id);
    if (!answer.accepted && readings.get(key)?.state === "reading")
      readings.set(key, { state: "failed", failure: readRefusal(answer.refusal) });
  } catch {
    if (readings.get(key)?.state === "reading")
      readings.set(key, { state: "failed", failure: "unavailable" });
  }
}

/** The quick look let go of what it showed: it may be dropped like any other. */
export function letGoReading(search: string, id: string) {
  const key = readingKey(mapFor(search) ?? "", id);
  if (pinnedReading === key) pinnedReading = null;
  if (readings.has(key)) heldReading(key);
}

/** A map's destinations and their subpages are its first slot's targets. */
const openWith = (search: string, target: MapTarget, background: boolean) =>
  run(
    background
      ? commands.homeOpenTargetBehind(search, 0, target)
      : commands.homeOpenTarget(search, 0, target),
  );

/** Opens a destination full, as a page of this desk; one already open is shown instead. */
export function openDestination(
  search: string,
  id: string,
  tab: string | null,
  background = false,
): Promise<Refused | null> {
  if (tab) {
    if (!background) tabs.activate(tab);
    return Promise.resolve(null);
  }
  return openWith(search, { kind: "destination", id }, background);
}

export function openSub(
  search: string,
  id: string,
  sub: string,
  tab: string | null,
  background = false,
): Promise<Refused | null> {
  if (tab) {
    if (!background) tabs.activate(tab);
    return Promise.resolve(null);
  }
  return openWith(search, { kind: "sub", id, sub }, background);
}

const keepRefusal = (error: WorkFailureV1): Refused =>
  error === "not_found"
    ? "gone"
    : error === "capacity" || error === "running" || error === "unavailable"
      ? "busy"
      : "failed";

/** Keeps a destination on the desk as a page of its own, beside its map. */
export async function keepDestination(search: string, id: string): Promise<Refused | null> {
  const current = watchScope();
  let reply;
  try {
    reply = await commands.homeKeepDestination(search, id);
  } catch {
    return current() ? "failed" : null;
  }
  if (!current()) return null;
  return reply.kind === "error" ? keepRefusal(reply.error) : null;
}

/** A picture of a reading, by its index: the address native serves it at, or null. */
export async function readingImage(
  search: string,
  id: string,
  index: number,
): Promise<Picture | null> {
  try {
    return admitReadingImage(
      await commands.homeMapReadingImage(search, id, index),
      search,
      id,
      index,
    );
  } catch {
    return null;
  }
}

/** Opens a link of a reading by its index: on this desk, or behind. */
export const openReadingLink = (search: string, id: string, link: number, background = false) =>
  run(commands.homeMapReadingLink(search, id, link, background));

let started = false;
/** Joins maps to Home: its model admits them and their readings are followed from here on. */
export function start() {
  if (started) return;
  started = true;
  admitMapsWith((...args) => mapSearch(...args, glances));
  whenReleased(() => {
    stopListening();
    glances.clear();
    pendingGlances.clear();
    readings.clear();
    readingOrder.length = 0;
    pinnedReading = null;
  });
  mapsArrived();
}
