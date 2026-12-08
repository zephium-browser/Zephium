import type {
  SidebarNodeView,
  SidebarSectionView,
  SplitGroupView,
  TabView,
} from "$shared/ipc/bindings";

export type SidebarFolderEntry = {
  kind: "folder";
  key: string;
  node: SidebarNodeView & { kind: { type: "folder"; name: string } };
  depth: number;
};

export type SidebarTabEntry = {
  kind: "tab";
  key: string;
  node: SidebarNodeView & { kind: { type: "tab"; tab_id: string } };
  tab: TabView;
  depth: number;
};

export type SidebarEntry = SidebarFolderEntry | SidebarTabEntry;

export type SidebarDisplayUnit =
  | SidebarFolderEntry
  | SidebarTabEntry
  | {
      kind: "split";
      key: string;
      tabs: SidebarTabEntry[];
      depth: number;
    }
  | SidebarSearchHead;

/** A search on the desk, heading the pages opened from it in the outline. */
export type SidebarSearchHead = {
  kind: "search";
  key: string;
  search: string;
  text: string;
  depth: 0;
};

export type SidebarTree = Record<SidebarSectionView, SidebarEntry[]>;

const EMPTY_TREE = (): SidebarTree => ({
  favorites: [],
  pinned: [],
  today: [],
});

/**
 * Admits Rust's bounded pre-order sidebar records into a renderable tree.
 *
 * Broken parent links and duplicate references are ignored. Any authoritative
 * TabView left without a valid node is appended to Today so the native
 * presentation barrier can still find exactly one row and fail independently
 * on its exact revision checks.
 */
// The last tree's tab entries, so a row whose tab, node and depth are all as
// they were keeps its entry object and the list leaves it alone.
let previousTabEntries = new Map<string, SidebarTabEntry>();

function tabEntry(
  node: SidebarTabEntry["node"],
  tab: TabView,
  depth: number,
  next: Map<string, SidebarTabEntry>,
): SidebarTabEntry {
  const key = `tab:${tab.id}`;
  const previous = previousTabEntries.get(key);
  const entry =
    previous !== undefined &&
    previous.tab === tab &&
    previous.depth === depth &&
    previous.node.id === node.id &&
    previous.node.parent_id === node.parent_id &&
    previous.node.section === node.section
      ? previous
      : { kind: "tab" as const, key, node, tab, depth };
  next.set(key, entry);
  return entry;
}

export function sidebarTree(
  nodes: readonly SidebarNodeView[],
  tabs: readonly TabView[],
): SidebarTree {
  const tree = EMPTY_TREE();
  const entries = new Map<string, SidebarTabEntry>();
  const tabsById = new Map(tabs.map((tab) => [tab.id, tab] as const));
  const admittedTabs = new Set<string>();
  const admittedNodes = new Map<
    string,
    { depth: number; section: SidebarSectionView; folder: boolean }
  >();

  for (const node of nodes) {
    if (admittedNodes.has(node.id)) continue;

    let depth = 0;
    if (node.parent_id !== null) {
      const parent = admittedNodes.get(node.parent_id);
      if (parent === undefined || !parent.folder || parent.section !== node.section) continue;
      depth = parent.depth + 1;
      if (depth > 64) continue;
    }

    if (node.kind.type === "folder") {
      const entry: SidebarFolderEntry = {
        kind: "folder",
        key: `folder:${node.id}`,
        node: node as SidebarFolderEntry["node"],
        depth,
      };
      admittedNodes.set(node.id, { depth, section: node.section, folder: true });
      tree[node.section].push(entry);
      continue;
    }

    const tab = tabsById.get(node.kind.tab_id);
    if (tab === undefined || admittedTabs.has(tab.id)) continue;
    const entry = tabEntry(node as SidebarTabEntry["node"], tab, depth, entries);
    admittedNodes.set(node.id, { depth, section: node.section, folder: false });
    admittedTabs.add(tab.id);
    tree[node.section].push(entry);
  }

  for (const tab of tabs) {
    if (admittedTabs.has(tab.id)) continue;
    const node: SidebarTabEntry["node"] = {
      id: tab.id,
      parent_id: null,
      section: "today",
      kind: { type: "tab", tab_id: tab.id },
    };
    tree.today.push(tabEntry(node, tab, 0, entries));
  }

  previousTabEntries = entries;
  return tree;
}

/**
 * Groups one section only when every authoritative split member is present.
 * Cross-section and malformed groups stay as independent rows; this never
 * clones or removes a presentation sentinel.
 */
export function sidebarDisplayUnits(
  section: SidebarSectionView,
  entries: readonly SidebarEntry[],
  splitGroup: SplitGroupView | null,
): SidebarDisplayUnit[] {
  if (splitGroup === null || splitGroup.members.length < 2) return [...entries];

  const positions = new Map<string, { index: number; entry: SidebarTabEntry }>();
  entries.forEach((entry, index) => {
    if (entry.kind === "tab") positions.set(entry.tab.id, { index, entry });
  });

  const ids = new Set<string>();
  const members: SidebarTabEntry[] = [];
  let insertionIndex = entries.length;
  for (const id of splitGroup.members) {
    const member = positions.get(id);
    if (member === undefined || ids.has(id)) return [...entries];
    ids.add(id);
    members.push(member.entry);
    insertionIndex = Math.min(insertionIndex, member.index);
  }

  const output: SidebarDisplayUnit[] = [];
  entries.forEach((entry, index) => {
    if (index === insertionIndex) {
      output.push({
        kind: "split",
        key: `split:${section}`,
        tabs: members,
        depth: Math.min(...members.map((member) => member.depth)),
      });
    }
    if (entry.kind !== "tab" || !ids.has(entry.tab.id)) output.push(entry);
  });
  return output;
}

/** Keep the real active tab visible even when its parent was folded. */
export function collapsedSidebarUnits(
  units: readonly SidebarDisplayUnit[],
  folded: ReadonlySet<string>,
  activeId: string | null,
): Set<string> {
  const hidden = new Set<string>();
  const ancestors: number[] = [];
  for (let index = 0; index < units.length; index++) {
    const unit = units[index]!;
    while (ancestors.length && ancestors[ancestors.length - 1]! >= unit.depth) ancestors.pop();
    if (ancestors.length) hidden.add(unit.key);
    if (unit.kind !== "folder" || !folded.has(unit.key)) continue;
    let hasActive = false;
    for (let childIndex = index + 1; childIndex < units.length; childIndex++) {
      const child = units[childIndex]!;
      if (child.depth <= unit.depth) break;
      if (
        (child.kind === "tab" && child.tab.id === activeId) ||
        (child.kind === "split" && child.tabs.some((entry) => entry.tab.id === activeId))
      ) {
        hasActive = true;
        break;
      }
    }
    if (!hasActive) ancestors.push(unit.depth);
  }
  return hidden;
}

/**
 * Today's rows while Home is on. The space's Home tab is drawn at the head of
 * the column, not here. Two or more pages opened from one search follow one
 * quiet title, where the first of them stood; a search's results page shows among them
 * only while it is in front. Nothing is reordered past its group, and a page
 * inside a folder or a split stays where it is.
 */
/** The same words asked of the same engine: one search, however often it was asked. */
const sameSearch = (search: NonNullable<TabView["search"]>) =>
  `${search.text.trim().replace(/\s+/gu, " ").toLocaleLowerCase()}\u0000${search.engine ?? ""}`;

/**
 * One row per page: of the rows on one address, the page in front, else the
 * newest, standing where the first of them stood.
 */
function onePerPage(members: readonly SidebarTabEntry[], activeId: string | null) {
  const rows: SidebarTabEntry[] = [];
  const at = new Map<string, number>();
  for (const member of members) {
    const url = member.tab.url;
    const held = url ? at.get(url) : undefined;
    if (url === null || held === undefined) {
      if (url) at.set(url, rows.length);
      rows.push(member);
    } else if (rows[held]!.tab.id !== activeId) rows[held] = member;
  }
  return rows;
}

export function homeDisplayUnits(
  units: readonly SidebarDisplayUnit[],
  activeId: string | null,
  nested = true,
  /**
   * Under a desk a search names itself for one page too: the page hangs from
   * it. The desk's tree also draws a search asked again as the latest asking
   * alone, holding the pages of both, and a page open twice as one row.
   */
  single = false,
): SidebarDisplayUnit[] {
  const groups = new Map<string, { search: string; text: string; members: SidebarTabEntry[] }>();
  const order: (SidebarDisplayUnit | string | null)[] = [];
  const slot = new Map<string, number>();
  for (const unit of units) {
    if (unit.kind !== "tab") {
      order.push(unit);
      continue;
    }
    if (unit.tab.home) continue;
    const search = unit.depth === 0 ? unit.tab.search : null;
    if (!search) {
      order.push(unit);
      continue;
    }
    if (search.results && unit.tab.id !== activeId) continue;
    const key = single ? sameSearch(search) : search.id;
    const group = groups.get(key);
    if (!group) {
      groups.set(key, { search: search.id, text: search.text, members: [unit] });
      slot.set(key, order.length);
      order.push(key);
      continue;
    }
    group.members.push(unit);
    if (group.search === search.id) continue;
    // Asked again: the latest asking names the group, where it stands.
    group.search = search.id;
    group.text = search.text;
    order[slot.get(key)!] = null;
    slot.set(key, order.length);
    order.push(key);
  }
  return order.flatMap((item) => {
    if (item === null) return [];
    if (typeof item !== "string") return [item];
    const group = groups.get(item)!;
    const members = single ? onePerPage(group.members, activeId) : group.members;
    // One page is just a page: a search is named only once it holds several.
    if (members.length < (single ? 1 : 2)) return members;
    const head: SidebarSearchHead = {
      kind: "search",
      key: `search:${group.search}`,
      search: group.search,
      text: group.text,
      depth: 0,
    };
    // The pages hang under their search, one step in: the outline is a tree.
    // Under a desk the search is the second level already, and its pages stay flush.
    if (!nested) return [head, ...members];
    return [head, ...members.map((member) => ({ ...member, depth: member.depth + 1 }))];
  });
}

/** A desk's pages in the left side, or the loose pages when `desk` is null. */
export type DeskGroup = {
  key: string;
  desk: string | null;
  entries: SidebarEntry[];
  /** Pages it holds, for its folded head. */
  count: number;
};

/**
 * Pages grouped by the desk they belong to: the current desk first, then the
 * others in the order given, then loose pages. Inside a group pinned pages
 * come first, then the rest in tree order. A folder keeps its subtree and
 * stays loose, a desk not named in `desks` holds nothing, and loose pinned
 * pages keep their own list. Each tab lands once, with its entry unchanged;
 * a desk with nothing to show has no group.
 */
export function groupByDesk(
  tree: Pick<SidebarTree, "pinned" | "today">,
  desks: readonly string[],
  current: string | null,
  activeId: string | null = null,
): { pinned: SidebarEntry[]; groups: DeskGroup[] } {
  const known = new Set(desks);
  const order = current !== null && known.has(current) ? [current] : [];
  for (const desk of desks) if (desk !== current) order.push(desk);
  const held = new Map<string | null, { pinned: SidebarEntry[]; rest: SidebarEntry[] }>();
  const loosePinned: SidebarEntry[] = [];
  const place = (entries: readonly SidebarEntry[], pinned: boolean) => {
    let desk: string | null = null;
    for (const entry of entries) {
      if (entry.depth === 0)
        desk =
          entry.kind === "tab" && entry.tab.desk_id && known.has(entry.tab.desk_id)
            ? entry.tab.desk_id
            : null;
      if (entry.kind === "tab" && entry.tab.home) continue;
      if (pinned && desk === null) {
        loosePinned.push(entry);
        continue;
      }
      let group = held.get(desk);
      if (!group) held.set(desk, (group = { pinned: [], rest: [] }));
      (pinned ? group.pinned : group.rest).push(entry);
    }
  };
  place(tree.pinned, true);
  place(tree.today, false);
  const groups: DeskGroup[] = [];
  for (const desk of [...order, null]) {
    const group = held.get(desk);
    if (!group) continue;
    const entries = [...group.pinned, ...group.rest];
    // A results page stands only while it is in front, as the list draws it.
    const count = entries.filter(
      (entry) => entry.kind === "tab" && (!entry.tab.search?.results || entry.tab.id === activeId),
    ).length;
    if (count === 0 && desk !== null) continue;
    groups.push({ key: desk === null ? "loose" : `desk:${desk}`, desk, entries, count });
  }
  return { pinned: loosePinned, groups };
}

/**
 * The rail's flat list while Home is on: Home first, then the rest in order,
 * with the pages of one search kept together where the first of them stood
 * and a results page only while it is in front.
 */
export function homeRailTabs(tabs: readonly TabView[], activeId: string | null): TabView[] {
  const home = tabs.filter((tab) => tab.home).slice(0, 1);
  const groups = new Map<string, TabView[]>();
  const order: (TabView | string)[] = [];
  for (const tab of tabs) {
    if (tab.home) continue;
    const search = tab.search;
    if (!search) {
      order.push(tab);
      continue;
    }
    if (search.results && tab.id !== activeId) continue;
    const group = groups.get(search.id);
    if (group) group.push(tab);
    else {
      groups.set(search.id, [tab]);
      order.push(search.id);
    }
  }
  return [
    ...home,
    ...order.flatMap((item) => (typeof item === "string" ? groups.get(item)! : [item])),
  ];
}
