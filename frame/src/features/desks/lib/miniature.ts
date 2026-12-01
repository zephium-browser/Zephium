import type { ThreadView } from "$shared/ipc/bindings";

/** What a desk's picture is drawn from: its own threads, never a capture. */
export type Miniature = {
  threads: { title: string; at: number; hosts: string[] }[];
};

const SHOWN = 4;
const HOSTS = 4;

export function miniature(threads: readonly ThreadView[]): Miniature {
  return {
    threads: threads
      .map((thread) => ({
        title: thread.title.replace(/\s+/gu, " ").trim(),
        at: thread.updated ?? 0,
        hosts: [
          ...new Set(thread.moments.flatMap((moment) => moment.pages.map((page) => page.host))),
        ]
          .filter(Boolean)
          .slice(0, HOSTS),
      }))
      .toSorted((a, b) => a.at - b.at)
      .slice(-SHOWN),
  };
}
