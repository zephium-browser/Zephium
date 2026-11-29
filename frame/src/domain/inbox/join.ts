import type {
  InboxGroup_Serialize as InboxGroup,
  InboxSection_Serialize as InboxSection,
} from "$shared/ipc/bindings";
import { itemKey } from "./transport";

const sameKey = (left: InboxGroup["key"], right: InboxGroup["key"]) =>
  JSON.stringify(left) === JSON.stringify(right);

/** A later page continues the section and group the earlier one ended in, each item once. */
export function joinSections(
  earlier: readonly InboxSection[],
  later: readonly InboxSection[],
): InboxSection[] {
  const seen = new Set(
    earlier.flatMap((section) =>
      section.groups.flatMap((group) => group.members.map((item) => itemKey(item.id))),
    ),
  );
  const joined = earlier.map((section) => ({ ...section, groups: [...section.groups] }));
  for (const section of later) {
    const groups = section.groups
      .map((group) => ({
        ...group,
        members: group.members.filter((item) => !seen.has(itemKey(item.id))),
      }))
      .filter((group) => group.members.length);
    if (!groups.length) continue;
    const last = joined.at(-1);
    if (!last || last.kind !== section.kind) {
      joined.push({ ...section, groups });
      continue;
    }
    const [first, ...rest] = groups;
    const tail = last.groups.at(-1);
    if (tail && sameKey(tail.key, first!.key))
      last.groups[last.groups.length - 1] = {
        ...tail,
        members: [...tail.members, ...first!.members],
      };
    else last.groups.push(first!);
    last.groups.push(...rest);
  }
  return joined;
}
