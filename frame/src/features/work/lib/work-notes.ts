import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { NoteSession } from "$domain/notes";
import type { ArtifactView, DocumentNodeView } from "$shared/ui/data/Artifact";
import type { ResultReference } from "./project-environment-results";

/** One note per result, whether its card is saved on the canvas or not. */
export const resultKey = (reference: ResultReference) =>
  `${reference.objective}:${reference.execution}:${reference.artifact}`;

type Mark = NonNullable<DocumentNodeView["marks"]>[number];

/** Characters that would read as Markdown syntax inside a line of prose. */
const escape = (text: string) => text.replace(/[\\`*_[\]<]/gu, "\\$&");
/** A line that would open a block where it should stay a paragraph. */
const lineStart = (text: string) =>
  text.replace(/^(\s*)([#>+-]|\d+[.)])(?=\s|$)/u, (_all, space: string, mark: string) =>
    mark.length > 1 ? `${space}${mark.slice(0, -1)}\\${mark.at(-1)}` : `${space}\\${mark}`,
  );

function wrap(text: string, marks: readonly Mark[]): string {
  const has = (type: string) => marks.some((mark) => mark.type === type);
  let out = has("code") ? `\`${text.replaceAll("`", "")}\`` : escape(text);
  if (has("italic")) out = `*${out}*`;
  if (has("bold")) out = `**${out}**`;
  const href = marks.find((mark) => mark.type === "link")?.attrs?.href;
  return href ? `[${out}](${href.replaceAll(")", "%29")})` : out;
}

function inline(nodes: readonly DocumentNodeView[]): string {
  return nodes
    .map((node) =>
      node.type === "text"
        ? wrap(node.text ?? "", node.marks ?? [])
        : node.type === "hardBreak"
          ? "\\\n"
          : "",
    )
    .join("");
}

const indent = (text: string, by: string) =>
  text
    .split("\n")
    .map((line, index) => (index && line ? by + line : line))
    .join("\n");

function block(node: DocumentNodeView): string {
  const children = node.content ?? [];
  switch (node.type) {
    case "paragraph":
      return lineStart(inline(children));
    case "heading":
      return `${"#".repeat(Math.min(6, Math.max(1, node.attrs?.level ?? 2)))} ${inline(children)}`;
    case "codeBlock":
      return `\`\`\`\n${children.map((child) => child.text ?? "").join("")}\n\`\`\``;
    case "blockquote":
      return blocks(children)
        .split("\n")
        .map((line) => (line ? `> ${line}` : ">"))
        .join("\n");
    case "bulletList":
    case "orderedList": {
      const start = node.attrs?.start ?? 1;
      return children
        .map((item, index) => {
          const marker = node.type === "bulletList" ? "-" : `${start + index}.`;
          return `${marker} ${indent(blocks(item.content ?? []), " ".repeat(marker.length + 1))}`;
        })
        .join("\n");
    }
    default:
      return blocks(children);
  }
}

const blocks = (nodes: readonly DocumentNodeView[]) =>
  nodes
    .map(block)
    .filter((text) => text.trim())
    .join("\n\n");

/**
 * A document or an answer as the person's note: its title as the heading,
 * then an answer's Markdown as written, or the formatted document, or its
 * paragraphs as written when it has no formatting.
 */
export function documentMarkdown(view: ArtifactView): string | null {
  const title = view.title.replace(/\s+/gu, " ").trim();
  if (view.content.kind === "answer") {
    const body = view.content.markdown.trim();
    const text = [title ? `# ${escape(title)}` : "", body].filter(Boolean).join("\n\n");
    return text ? `${text}\n` : null;
  }
  if (view.content.kind !== "document") return null;
  let nodes = view.content.formatted?.document.content ?? null;
  // A document that opens on its own title says it once.
  const first = nodes?.[0];
  if (first?.type === "heading" && inline(first.content ?? []).trim() === escape(title))
    nodes = nodes!.slice(1);
  const body = nodes
    ? blocks(nodes)
    : view.content.paragraphs
        .map((paragraph) => paragraph.trim())
        .filter(Boolean)
        .join("\n\n");
  const text = [title ? `# ${escape(title)}` : "", body].filter(Boolean).join("\n\n");
  return text ? `${text}\n` : null;
}

/**
 * The notes written from results in this canvas, while it is open. The note
 * itself lives in Notes; this only remembers which one a result became.
 */
export class WorkNotes {
  #notes = new SvelteMap<string, string>();
  #saving = new SvelteSet<string>();
  #failed = new SvelteSet<string>();

  #writing = false;
  #unconfirmed: { source: string | object; version: number } | null = null;

  /** The result key or the open picker owns a retry, even after an automatic save. */
  async create(source: string | object, markdown: string, session: NoteSession | null) {
    if (!session?.active || this.#writing) return null;
    this.#writing = true;
    try {
      const draft = this.#unconfirmed;
      if (
        draft?.source === source &&
        draft.version === session.note?.version &&
        session.markdown === markdown
      ) {
        if (!(await session.flush()) || session.note?.version !== draft.version) return null;
      } else {
        // A refused close leaves the previous note open, possibly with exactly this text.
        if (!(await session.create(markdown))) return null;
      }
      const note = session.note;
      if (!session.active || !note || session.markdown !== markdown) return null;
      if (!note.id || session.saveState !== "saved") {
        this.#unconfirmed = { source, version: note.version };
        return null;
      }
      this.#unconfirmed = null;
      return note.id;
    } catch {
      return null;
    } finally {
      this.#writing = false;
    }
  }

  note(key: string): string | undefined {
    return this.#notes.get(key);
  }

  saving(key: string): boolean {
    return this.#saving.has(key);
  }

  get failed(): boolean {
    return this.#failed.size > 0;
  }

  dismiss() {
    this.#failed.clear();
  }

  /** Writes the Markdown as a new note; only when asked, and once per result. */
  async save(key: string, markdown: string, session: NoteSession | null): Promise<string | null> {
    const known = this.#notes.get(key);
    if (known || this.#saving.has(key)) return known ?? null;
    this.#saving.add(key);
    this.#failed.delete(key);
    try {
      const id = await this.create(key, markdown, session);
      if (id) this.#notes.set(key, id);
      else this.#failed.add(key);
      return id;
    } finally {
      this.#saving.delete(key);
    }
  }
}
