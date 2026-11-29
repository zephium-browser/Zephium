import { events } from "$shared/ipc/native-events";
import type { SystemChanged, SystemTopicV1 } from "$shared/ipc/bindings";

/** Hears native's system changes to one profile's topics. Install it before the first read so
 *  a change made meanwhile is not missed. */
export function watchSystem(
  profile: string,
  topics: readonly SystemTopicV1[],
  changed: (change: SystemChanged) => void,
): Promise<() => void> {
  return events.systemChanged.listen(({ payload }) => {
    if (
      typeof payload !== "object" ||
      payload === null ||
      payload.profile !== profile ||
      !Array.isArray(payload.topics)
    )
      return;
    if (topics.some((topic) => payload.topics.includes(topic))) changed(payload);
  });
}

/** Runs one read at a time. Asking again while one runs runs it once more afterwards, however
 *  often it was asked, so a burst of changes costs at most two reads. */
export function coalesce(read: () => Promise<void>): () => Promise<void> {
  let running: Promise<void> | null = null;
  let again = false;
  return () => {
    if (running) {
      again = true;
      return running;
    }
    running = (async () => {
      do {
        again = false;
        await read();
      } while (again);
    })().finally(() => (running = null));
    return running;
  };
}

/** A count native sent, or null when it is not one. */
export const count = (value: unknown): number | null =>
  typeof value === "number" && Number.isInteger(value) && value >= 0 ? value : null;
