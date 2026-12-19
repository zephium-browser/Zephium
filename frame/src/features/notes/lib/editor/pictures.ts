import { closeHistory } from "@tiptap/pm/history";
import type { Transaction } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import type { MarkdownDocument } from "../markdown/document";
import { markdownSlice } from "./behaviour";
import { pictureHeaders } from "./picture-header";
import { IMAGE_BYTES, NOTE_BYTES } from "$shared/lib/note-picture";

const PREFIX = "data:image/png;base64,";

export type PictureError = "image" | "size" | null;

export function picturePaste(
  markdown: MarkdownDocument,
  editingSession: () => number,
  report: (error: PictureError) => void,
) {
  // Keep one decode in flight. A newer paste replaces the waiting one and
  // retires the active result, even if the caret has not moved.
  let reading = false;
  let queued: (() => void) | null = null;
  return (view: EditorView, event: ClipboardEvent) => {
    const files = event.clipboardData?.files;
    const file = files?.length === 1 ? files[0] : null;
    const state = view.state;
    const { selection } = state;
    if (
      !view.editable ||
      view.composing ||
      selection.$from.parent.type.spec.code ||
      selection.$from.marks().some((mark) => mark.type.spec.code)
    )
      return false;
    const bytes = (tr: Transaction) =>
      new TextEncoder().encode(markdown.serialize(tr.doc)).byteLength;
    const insert = (tr: Transaction) => {
      if (!tr.docChanged) return report("image");
      if (bytes(tr) > NOTE_BYTES) return report("size");
      view.dispatch(tr.setMeta("paste", true).setMeta("uiEvent", "paste").scrollIntoView());
    };

    // Notes copies both Markdown and HTML. The HTML span alone loses its source.
    if (!files?.length) {
      const text = event.clipboardData?.getData("text/plain") ?? "";
      if (!text.includes(`](${PREFIX}`) || !text.includes("![")) return false;
      const html = event.clipboardData?.getData("text/html");
      if (html && !html.includes("data-raw-inline")) return false;
      const slice = text.length <= NOTE_BYTES && markdownSlice(state.schema, text);
      if (slice) insert(closeHistory(state.tr).replaceSelection(slice));
      else report(text.length > NOTE_BYTES ? "size" : "image");
      return true;
    }
    if (!file || !pictureHeaders.has(file.type)) return false;
    report(null);
    const session = editingSession();
    const current = () =>
      !queued &&
      !view.isDestroyed &&
      view.editable &&
      !view.composing &&
      view.state === state &&
      editingSession() === session;
    const withPicture = (url: string) => {
      const node = state.schema.nodes.rawInline!.create({ source: `![](${url})` });
      return closeHistory(state.tr).replaceSelectionWith(node, false);
    };
    const start = () => {
      if (!current()) return;
      // Measure the replacement with an empty payload. Each four base64
      // characters leave room for three bytes of PNG data.
      const remaining = NOTE_BYTES - bytes(withPicture(PREFIX));
      const limit = Math.min(IMAGE_BYTES, 3 * Math.floor(remaining / 4));
      if (limit <= 0) return report("size");
      reading = true;
      void import("./read-picture")
        .then(({ readPicture }) => readPicture(file, limit, current))
        .then((url) => {
          if (!current()) return;
          if (url === "size") return report("size");
          if (!url?.startsWith(PREFIX)) return report("image");
          insert(withPicture(url));
        })
        .catch(() => {
          if (current()) report("image");
        })
        .finally(() => {
          reading = false;
          const next = queued;
          queued = null;
          next?.();
        });
    };
    if (reading) queued = start;
    else start();
    return true;
  };
}
