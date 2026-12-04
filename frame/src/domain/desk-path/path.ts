import type {
  HomeDeskPageV1,
  HomeDeskV1,
  HomeSearchV1_Serialize,
  IconRef,
  SearchEngine,
  TabView,
} from "$shared/ipc/bindings";
import {
  clean,
  fitId,
  fitPicture,
  fitPreview,
  MAX_LABEL,
  rootPage,
  type Picture,
} from "$domain/home";
import { grow, type Grown } from "$shared/lib/tree";

/**
 * The path the person took on a desk: each search they asked, the pages they
 * opened from it, and the pages opened from those, one branch per new tab. A
 * tab that navigates advances its own node. Native keeps who opened what; this
 * is its projection, never an address.
 */
export type DeskPathNode = {
  /** `search:<id>` or `page:<desk page id>`, stable for the life of the record. */
  id: string;
  kind: "search" | "page";
  /** The search the node belongs to, or null for a page opened on its own. */
  search: string | null;
  /** The query, or the page's title; page text, shown as text only. */
  title: string;
  /** The page's host; empty for a search. */
  site: string;
  /** The search's engine, for its mark; null for a page. */
  engine: SearchEngine | null;
  /** Its tab while one shows it: the results tab for a search. */
  tab: string | null;
  icon: IconRef | null;
  /** The page as it was last seen, at display size; the results page for a search. */
  picture: Picture | null;
  preview: Picture | null;
  children: readonly DeskPathNode[];
};

const title = (text: string) => clean(text, MAX_LABEL);

function pageNode(
  page: HomeDeskPageV1,
  tabs: ReadonlyMap<string, TabView>,
  children: readonly DeskPathNode[],
): DeskPathNode {
  const tab = page.tab && !page.closed ? tabs.get(page.tab) : undefined;
  const site = title(page.host);
  return {
    id: `page:${page.id}`,
    kind: "page",
    search: page.search,
    title: title(tab?.title || page.title) || site,
    site,
    engine: null,
    tab: tab?.id ?? null,
    icon: tab?.icon ?? null,
    picture: fitPicture(page.picture),
    preview: fitPreview(page.preview),
    children,
  };
}

/**
 * A desk's path from native's records, oldest search first, then the pages
 * opened on their own. Bounded by what native sends: its searches and kept pages.
 */
export function pathOf(
  desk: HomeDeskV1 | null | undefined,
  searches: readonly HomeSearchV1_Serialize[],
  tabs: ReadonlyMap<string, TabView> = new Map(),
): DeskPathNode[] {
  if (!desk) return [];
  const asked = new Map(
    searches.flatMap((search) => {
      const id = fitId(search.id);
      return id ? [[id, search] as const] : [];
    }),
  );
  const pages = desk.pages.filter((page) => fitId(page.id));
  const roots = new Map<string, HomeDeskPageV1>();
  for (const page of pages)
    if (page.search && rootPage(page) && !roots.has(page.search)) roots.set(page.search, page);
  const linked = pages
    .filter((page) => !(page.search && roots.get(page.search) === page))
    .map((page) => ({ id: page.id, parent: page.parent, page }));
  const grown = grow(linked);
  const node = ({ item, children }: Grown<(typeof linked)[number]>): DeskPathNode =>
    pageNode(item.page, tabs, children.map(node));
  const under = new Map<string, DeskPathNode[]>();
  const alone: DeskPathNode[] = [];
  for (const tree of grown) {
    const search = tree.item.page.search;
    if (search && asked.has(search)) {
      const held = under.get(search);
      if (held) held.push(node(tree));
      else under.set(search, [node(tree)]);
    } else alone.push(node(tree));
  }
  const ordered = [...asked.values()].sort((a, b) => (a.at_ms ?? 0) - (b.at_ms ?? 0));
  const out: DeskPathNode[] = [];
  for (const search of ordered) {
    const root = roots.get(search.id);
    const children = under.get(search.id) ?? [];
    // An address opened from the field is its page, not a search.
    if (search.kind === "address") {
      if (root) out.push(pageNode(root, tabs, children));
      else out.push(...children);
      continue;
    }
    const text = title(search.text);
    if (!text) {
      out.push(...children);
      continue;
    }
    const tab = root?.tab && !root.closed ? (tabs.get(root.tab)?.id ?? null) : null;
    out.push({
      id: `search:${search.id}`,
      kind: "search",
      search: search.id,
      title: text,
      site: "",
      engine: search.engine ?? null,
      tab,
      icon: null,
      picture: fitPicture(search.results_picture) ?? fitPicture(root?.picture),
      preview: null,
      children,
    });
  }
  return [...out, ...alone];
}
