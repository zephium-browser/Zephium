import type { DeskPageId, ThreadId, ThreadView as NativeThread } from "$shared/ipc/bindings";
import { desks } from "$domain/desks";
import { ledgerRows, mergePages, type LedgerEntry } from "./thread-view";

export { deskThreads, type LedgerEntry, type ThreadView } from "./thread-view";

/* Native's threads for the desk in front, read again as it changes, and the thread intents. */

type Answer<T> = { ok: true; value: T } | { ok: false };

const READ_DELAY_MS = 200;
/** Pages of 32 moments read at most: the desk draws its recent threads, not its history. */
const READ_PAGES = 4;

let read = $state.raw<{ desk: string; threads: readonly NativeThread[] } | null>(null);
let serial = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

/**
 * Reads the desk's threads again shortly after something on it changed; the
 * newest read wins. A desk native does not keep (a private window) has none.
 */
export function follow(desk: string | null): () => void {
  const mine = ++serial;
  clearTimeout(timer);
  if (!desk) {
    read = null;
    return () => {};
  }
  if (read && read.desk !== desk) read = null;
  timer = setTimeout(() => void load(desk, mine), READ_DELAY_MS);
  return () => {
    if (mine === serial) clearTimeout(timer);
  };
}

async function load(desk: string, mine: number) {
  const pages: NativeThread[][] = [];
  let after: string | null = null;
  for (let page = 0; page < READ_PAGES; page++) {
    const reply = await desks.threads(desk, after);
    if (mine !== serial) return;
    if (!reply.ok || reply.value.view.desk !== desk) {
      if (page === 0) return;
      break;
    }
    pages.push(reply.value.view.threads);
    after = reply.value.view.next;
    if (!after) break;
  }
  read = { desk, threads: mergePages(pages) };
}

/** The desk's threads as native last answered, or null before it has. */
export const native = (desk: string | null): readonly NativeThread[] | null =>
  desk && read?.desk === desk ? read.threads : null;

/** The thread intents, as native answers them on the desk named. */
export const threadCommands = {
  async moveMoment(desk: string, moment: string, thread: ThreadId): Promise<Answer<null>> {
    const done = await desks.moveMoment(desk, moment, thread);
    if (done.ok) refresh(desk);
    return done.ok ? { ok: true, value: null } : { ok: false };
  },
  async split(desk: string, moment: string): Promise<Answer<null>> {
    const done = await desks.splitMoment(desk, moment);
    if (done.ok) refresh(desk);
    return done.ok ? { ok: true, value: null } : { ok: false };
  },
  async pinPage(desk: string, page: DeskPageId, pinned: boolean): Promise<Answer<null>> {
    const done = await desks.pinPage(desk, page, pinned);
    if (done.ok) refresh(desk);
    return done.ok ? { ok: true, value: null } : { ok: false };
  },
  async momentLedger(desk: string, moment: string): Promise<Answer<readonly LedgerEntry[]>> {
    const reply = await desks.momentLedger(desk, moment);
    if (!reply.ok) return { ok: false };
    return { ok: true, value: ledgerRows(reply.value.contacts) };
  },
};

function refresh(desk: string) {
  if (read?.desk === desk) follow(desk);
}
