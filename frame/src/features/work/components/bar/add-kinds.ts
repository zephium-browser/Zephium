import type { MenuEntry } from "$shared/ui/Menu";
import * as m from "$shared/i18n/messages";
import {
  CheckListIcon,
  File01Icon,
  Image01Icon,
  Link01Icon,
  StickyNote03Icon,
  Table01Icon,
} from "../../lib/icons";

/** A card the person puts down themselves, empty and ready to fill. */
export type BlockKind = "note" | "checklist" | "table" | "calendar";
export type AddKind = Exclude<BlockKind, "calendar"> | "link" | "image" | "file";

const BLOCKS = [
  { id: "note", icon: StickyNote03Icon, label: m.work_block_note },
  { id: "checklist", icon: CheckListIcon, label: m.work_block_checklist },
  { id: "table", icon: Table01Icon, label: m.work_block_table },
] as const;
const IMPORTS = [
  { id: "image", icon: Image01Icon, label: m.work_add_image },
  { id: "link", icon: Link01Icon, label: m.work_add_link },
  { id: "file", icon: File01Icon, label: m.work_add_file },
] as const;

/** Add's rows: the cards made here, then what comes in from elsewhere. */
export function addEntries(disabled = false): MenuEntry[] {
  const row = (one: (typeof BLOCKS)[number] | (typeof IMPORTS)[number]): MenuEntry => ({
    kind: "item",
    id: one.id,
    label: one.label(),
    icon: one.icon,
    disabled,
  });
  return [...BLOCKS.map(row), { kind: "separator" }, ...IMPORTS.map(row)];
}

const KINDS = new Set<string>([...BLOCKS, ...IMPORTS].map((one) => one.id));
export const addKind = (id: string): AddKind | null => (KINDS.has(id) ? (id as AddKind) : null);
