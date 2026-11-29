import type { Snippet } from "svelte";
import type { DeskComposer } from "$domain/work-environment";

/** What the field's + can attach to a request. */
export type AttachKind = "page" | "pages" | "file" | "note" | "selection" | "task";

/** Something going with the request, drawn as a chip before the words. */
export type FieldChipItem = {
  id: string;
  kind: AttachKind;
  /** Page-derived or person-given text, drawn as text only. */
  label: string;
  /** A page's own mark from Rust's bounded raster, when it has one. */
  site?: { image: ImageData | null; tone?: "dark" | "light" | "mid" } | null;
};

/**
 * What the agent's composer offers the field's +. `page` is offered only
 * while a page of this desk is open, `selection` only while a page holds a
 * selection; the pickers behind `pages`, `file` and `note` are the
 * composer's own.
 */
type FieldAttach = {
  readonly offered: readonly AttachKind[];
  readonly chips: readonly FieldChipItem[];
  attach: (kind: AttachKind) => void;
  remove: (id: string) => void;
};

/**
 * The desk's composer as the field reads it. The model goes at the strip's
 * start, the voice at its end and attachments behind the +; a composer
 * without them keeps its `lead` and `trail` where they were.
 */
export type FieldComposer = DeskComposer & {
  readonly model?: Snippet;
  readonly voice?: Snippet;
  readonly attach?: FieldAttach;
};

/** The + menu's rows, in order, with Task shown but not yet offered. */
export const ATTACH_ROWS: readonly AttachKind[] = [
  "page",
  "pages",
  "file",
  "note",
  "selection",
  "task",
];

/** Rows shown only while they apply; the rest stay put so the menu never shifts. */
export const attachShown = (kind: AttachKind, offered: readonly AttachKind[]) =>
  (kind !== "page" && kind !== "selection") || offered.includes(kind);
