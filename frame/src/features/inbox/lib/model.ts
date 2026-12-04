import type {
  InboxCounts,
  InboxGroup_Serialize as InboxGroup,
  InboxItem_Serialize as InboxItem,
  InboxKind,
  InboxOption,
  InboxSection_Serialize as InboxSection,
} from "$shared/ipc/bindings";
import { itemKey } from "$domain/inbox";

export type { InboxItem, InboxKind, InboxOption };

/** One line of the drawn Inbox. Every line is a direct child of one list, so motion,
 *  focus and paging see a single order. */
export type Row =
  | { kind: "section"; key: string; section: InboxKind; count: number; folded: boolean }
  | {
      kind: "group";
      key: string;
      section: InboxKind;
      group: NonNullable<InboxGroup["key"]>;
      members: InboxItem[];
      open: boolean;
    }
  | { kind: "item"; key: string; section: InboxKind; item: InboxItem; grouped: boolean };

const COUNT: Record<InboxKind, keyof InboxCounts> = {
  needs_you: "needs_you",
  result: "results",
  update: "updates",
  capture: "captures",
};

export const keyOf = (item: InboxItem) => itemKey(item.id);
const groupKeyOf = (section: InboxKind, group: NonNullable<InboxGroup["key"]>) =>
  `group:${section}:${JSON.stringify(group)}`;

/**
 * The sections as lines. A group of two or more open members is one line until it is
 * opened; items the person has just acted on are left out while that settles.
 * Only what waits on the person is open: results and updates stay folded to their
 * heading until asked for, and captures live in Tasks. With the task layer off only
 * Needs you shows: agents and approvals have no other home.
 */
export function rowsOf(
  sections: readonly InboxSection[],
  options: {
    counts: InboxCounts | null;
    open: ReadonlySet<string>;
    hidden: (item: InboxItem) => boolean;
    needsOnly: boolean;
    /** Kinds drawn as a folded heading only. */
    quiet?: readonly InboxKind[];
    /** Kinds left out altogether. */
    leave?: readonly InboxKind[];
  },
): Row[] {
  const rows: Row[] = [];
  for (const section of sections) {
    if (options.needsOnly && section.kind !== "needs_you") continue;
    if (options.leave?.includes(section.kind)) continue;
    const folded = options.quiet?.includes(section.kind) ?? false;
    const lines: Row[] = [];
    let shown = 0;
    for (const group of section.groups) {
      const members = group.members.filter((item) => !options.hidden(item));
      if (!members.length) continue;
      shown += members.length;
      if (group.key && members.length > 1) {
        const key = groupKeyOf(section.kind, group.key);
        const open = options.open.has(key);
        lines.push({ kind: "group", key, section: section.kind, group: group.key, members, open });
        if (open)
          for (const item of members)
            lines.push({
              kind: "item",
              key: keyOf(item),
              section: section.kind,
              item,
              grouped: true,
            });
        continue;
      }
      for (const item of members)
        lines.push({ kind: "item", key: keyOf(item), section: section.kind, item, grouped: false });
    }
    if (!lines.length) continue;
    // Native's count covers pages not read yet; what is held back here is not counted.
    const total = options.counts?.[COUNT[section.kind]] ?? shown;
    const held = section.groups.reduce(
      (sum, group) => sum + group.members.filter(options.hidden).length,
      0,
    );
    rows.push({
      kind: "section",
      key: `section:${section.kind}`,
      section: section.kind,
      count: Math.max(shown, total - held),
      folded,
    });
    if (!folded) rows.push(...lines);
  }
  return rows;
}

/** The lines the cursor stops at, in order. */
export const stops = (rows: readonly Row[]) => rows.filter((row) => row.kind !== "section");

/** The items a line stands for: one, or every member of a group. */
export const itemsOf = (row: Row): InboxItem[] =>
  row.kind === "item" ? [row.item] : row.kind === "group" ? row.members : [];

export const recommended = (item: InboxItem): InboxOption | null =>
  item.options.find((option) => option.id === item.recommendation?.option) ?? null;

/** The answer drawn as the lead: the recommended one, else the one native marks primary,
 *  else a once-only yes. A question with no yes has no lead. */
export const leadOption = (item: InboxItem): InboxOption | null =>
  recommended(item) ??
  item.options.find((option) => option.tone === "primary") ??
  item.options.find((option) => option.class === "affirm" && option.once) ??
  null;

/** An agent asking to run a command, whose detail is the command itself. */
export const asksToRun = (item: InboxItem) =>
  item.source.kind === "agent" &&
  item.options.some((option) => option.label === "allow" || option.label === "allow_always") &&
  !/^\d+ files$/u.test(item.detail);

/** Dangerous answers are only ever chosen on their own button, never by a key. */
export const dangerous = (item: InboxItem, option: InboxOption) =>
  option.tone === "danger" || (item.danger && option.class === "affirm");

/** Answers that only take the person somewhere; native has nothing to apply. */
export const navigates = (option: InboxOption) =>
  option.effect.kind === "open_settings" ||
  option.effect.kind === "review_on_github" ||
  option.effect.kind === "reply" ||
  option.effect.kind === "make_tasks";

/** Answers that can be taken back, so they wait a moment before they are sent. */
export const reversible = (option: InboxOption) =>
  option.effect.kind === "task_done" ||
  option.effect.kind === "task_cancel" ||
  option.effect.kind === "task_ready" ||
  option.effect.kind === "task_take_back" ||
  option.effect.kind === "dismiss" ||
  option.effect.kind === "accept_result" ||
  option.effect.kind === "schedule";

export const dismissOption = (item: InboxItem) =>
  item.options.find((option) => option.effect.kind === "dismiss") ?? null;

export type BatchVerb = "affirm" | "negate" | "dismiss";

/** What the selection can be answered with at once: a verb any member takes. */
/** Yes-to-all takes only once-answers; no-to-all leaves dismissing to its own verb. */
const answers = (option: InboxOption, verb: "affirm" | "negate") =>
  option.class === verb && (verb === "affirm" ? option.once : option.effect.kind !== "dismiss");

export function verbsFor(items: readonly InboxItem[]): BatchVerb[] {
  const has = (verb: "affirm" | "negate") =>
    items.some((item) => item.options.some((option) => answers(option, verb)));
  const verbs: BatchVerb[] = [];
  if (has("affirm")) verbs.push("affirm");
  if (has("negate")) verbs.push("negate");
  if (items.some((item) => dismissOption(item))) verbs.push("dismiss");
  return verbs;
}

/** The option a whole group's verb stands for, read from its first member that has one. */
export const optionFor = (items: readonly InboxItem[], verb: "affirm" | "negate") =>
  items.flatMap((item) => item.options).find((option) => answers(option, verb)) ?? null;

/** The items of the section a line is in, for a typed answer with nothing selected. */
export function sectionItems(rows: readonly Row[], section: InboxKind): InboxItem[] {
  const items = new Map<string, InboxItem>();
  for (const row of rows)
    if (row.section === section) for (const item of itemsOf(row)) items.set(keyOf(item), item);
  return [...items.values()];
}
