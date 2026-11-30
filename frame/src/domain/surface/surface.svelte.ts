import { listenAll } from "$shared/lib/lifecycle";
import { flushSync } from "svelte";
import { commands } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";
import { events } from "$shared/ipc/native-events";

export type BrowserPage =
  "settings" | "extensions" | "history" | "downloads" | "tasks" | "notes" | "time" | "source";
let page = $state<BrowserPage | null>(null);
let error = $state(false);
let returning = $state(false);
let returnFallback: ReturnType<typeof setTimeout> | undefined;
let generation = 0;
let navigationEpoch = 0;
let stop: (() => void) | null = null;
let observationLifetime = new AbortController();
let initialized = false;
let initializing: Promise<void> | null = null;
export const currentPage = () => page;
/** A tool open in full: the page a panel's full mode opens. Tasks and Automations ride the
 *  "tasks" page but are full main-view pages, so the left side stays open beside them. */
export const toolPage = () =>
  page === "notes" || page === "time" || page === "history" || page === "downloads";
export const navigationFailed = () => error;
/**
 * The chrome has taken the page down but native has not yet confirmed it is
 * gone; until then native still holds the page in front of the window.
 */
export const returnPending = () => returning;
function settleReturn() {
  clearTimeout(returnFallback);
  returning = false;
}
async function initialize(epoch: number) {
  const listeners = await listenAll([
    events.browserReturn.listen(() => {
      if (epoch !== generation) return;
      clearTimeout(returnFallback);
      // Native always confirms; the fallback only keeps a lost confirmation from holding the desk.
      returnFallback = setTimeout(settleReturn, 5000);
      flushSync(() => {
        returning = true;
        page = null;
      });
    }),
    events.uiCommand.listen(({ payload }) => {
      if (epoch !== generation) return;
      if (payload === "browser.return-failed") {
        navigationEpoch++;
        settleReturn();
        error = true;
        return;
      }
      const destination = payload.startsWith("browser.") ? payload.slice(8) : "";
      const confirmed: BrowserPage | null | undefined =
        destination === "return"
          ? null
          : destination === "settings" ||
              destination === "extensions" ||
              destination === "history" ||
              destination === "downloads" ||
              destination === "tasks" ||
              destination === "notes" ||
              destination === "time" ||
              destination === "source"
            ? destination
            : undefined;
      if (confirmed !== undefined) {
        navigationEpoch++;
        flushSync(() => {
          settleReturn();
          error = false;
          page = confirmed;
        });
      }
    }),
  ]);
  if (epoch !== generation) {
    for (const unsubscribe of listeners) unsubscribe();
  } else {
    initialized = true;
    stop = () => {
      for (const unsubscribe of listeners) unsubscribe();
    };
  }
}
export function init(): Promise<void> {
  if (initializing) return initializing;
  if (initialized) return Promise.resolve();
  if (observationLifetime.signal.aborted) observationLifetime = new AbortController();
  const task = initialize(++generation);
  initializing = task;
  void task.then(
    () => {
      if (initializing === task) initializing = null;
    },
    () => {
      if (initializing === task) initializing = null;
    },
  );
  return task;
}
export function dispose() {
  generation++;
  observationLifetime.abort();
  initialized = false;
  initializing = null;
  navigationEpoch++;
  stop?.();
  stop = null;
  page = null;
  error = false;
  settleReturn();
}
export async function open(next: BrowserPage | null) {
  const request = ++navigationEpoch;
  const fail = () => {
    if (request === navigationEpoch) error = true;
  };
  error = false;
  try {
    const result = await settle(
      commands.runCommand(`browser.${next ?? "return"}`),
      5000,
      observationLifetime.signal,
    );
    if (result.outcome === "failed" || result.outcome === "rejected") fail();
  } catch {
    fail();
  }
}

/** Closes the current page, returning to the one it was opened over. */
export function close() {
  return open(null);
}
