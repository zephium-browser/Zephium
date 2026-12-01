import type { TabView, ThreadView } from "$shared/ipc/bindings";

/** What a desk's picture is drawn from: its own threads, else the pages kept on it; never a capture. */
export type Miniature = {
  threads: { title: string; at: number; hosts: string[] }[];
  /** Kept pages it holds that no tab here shows, when nothing else draws it. */
  pages?: number;
};

const SHOWN = 4;
const HOSTS = 4;

const line = (text: string) => text.replace(/\s+/gu, " ").trim();

export function miniature(threads: readonly ThreadView[]): Miniature {
  return {
    threads: threads
      .map((thread) => ({
        title: line(thread.title),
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

const hostOf = (url: string | null | undefined) =>
  (url && URL.canParse(url) ? URL.parse(url)!.hostname : "").replace(/\.$/u, "");

/**
 * A desk with no threads, drawn from its kept pages: each page a card, the
 * last one leading. With no page listed here it says how many it keeps.
 */
export function keptMiniature(
  pages: readonly Pick<TabView, "title" | "url">[],
  count: number,
): Miniature {
  if (pages.length === 0) return { threads: [], pages: Math.max(0, count) };
  return {
    threads: pages.slice(-SHOWN).map((page) => {
      const host = hostOf(page.url);
      return { title: line(page.title) || host, at: 0, hosts: host ? [host] : [] };
    }),
  };
}
