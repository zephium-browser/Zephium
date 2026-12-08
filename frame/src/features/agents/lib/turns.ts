import type { AgentItemV1, FileDiff } from "$shared/ipc/bindings";

/** One line of the transcript as it is drawn: a message, a plan, or a run of folded work. */
export type TranscriptRow =
  | { kind: "item"; key: string; id: string }
  | { kind: "work"; key: string; ids: readonly string[]; turn: string }
  | { kind: "changes"; key: string; turn: string };

const WORK = new Set(["reasoning", "command", "tool", "search", "subagent", "file_change"]);
const isWork = (item: AgentItemV1) =>
  WORK.has(item.body.kind) || (item.body.kind === "notice" && item.body.level !== "error");

/**
 * Work between two messages folds into one row; a turn that changed files
 * ends with its changes. Keys stay stable while a run grows, so a streaming
 * row keeps its place and its measured height.
 */
export function transcriptRows(
  ids: readonly string[],
  item: (id: string) => AgentItemV1 | undefined,
  diffs: ReadonlyMap<string, string> = new Map(),
  /** The turn the agent is still on; its changes are summed once it ends. */
  open: string | null = null,
): TranscriptRow[] {
  const rows: TranscriptRow[] = [];
  let run: { key: string; ids: string[]; turn: string } | null = null;
  const changed = new Set<string>();
  let turn: string | null = null;
  const closeTurn = () => {
    if (turn !== null && turn !== open && (changed.has(turn) || diffs.has(turn)))
      rows.push({ kind: "changes", key: `changes:${turn}`, turn });
  };
  for (const id of ids) {
    const current = item(id);
    if (!current) continue;
    if (current.turn !== turn) {
      run = null;
      closeTurn();
      turn = current.turn;
    }
    if (current.body.kind === "file_change" && current.body.files.length) changed.add(turn);
    if (isWork(current)) {
      if (run) run.ids.push(id);
      else {
        run = { key: `work:${id}`, ids: [id], turn };
        rows.push({ kind: "work", ...run });
      }
      continue;
    }
    run = null;
    rows.push({ kind: "item", key: id, id });
  }
  closeTurn();
  return rows.map((row) => (row.kind === "work" ? { ...row, ids: [...row.ids] } : row));
}

/** Every file a turn touched, once each: its newest diff and the sum of its lines. */
export function turnFiles(
  ids: readonly string[],
  item: (id: string) => AgentItemV1 | undefined,
  turn: string,
): FileDiff[] {
  const files = new Map<string, FileDiff>();
  for (const id of ids) {
    const current = item(id);
    if (current?.turn !== turn || current.body.kind !== "file_change") continue;
    for (const file of current.body.files) {
      const known = files.get(file.path);
      files.set(
        file.path,
        known
          ? {
              ...file,
              kind: known.kind.kind === "add" ? known.kind : file.kind,
              diff: `${known.diff}\n${file.diff}`,
              added: known.added + file.added,
              removed: known.removed + file.removed,
            }
          : file,
      );
    }
  }
  return [...files.values()];
}

export type WorkCounts = {
  commands: number;
  reads: number;
  edits: number;
  searches: number;
  failed: number;
};

const READS = /^(read|view|open|cat|glob|grep|ls|list|search_files|read_file)/iu;

export function workCounts(items: readonly AgentItemV1[]): WorkCounts {
  const counts: WorkCounts = { commands: 0, reads: 0, edits: 0, searches: 0, failed: 0 };
  const edited = new Set<string>();
  for (const { body, status } of items) {
    if (status === "failed") counts.failed += 1;
    if (body.kind === "command") {
      counts.commands += 1;
      if (body.exit_code !== null && body.exit_code !== 0) counts.failed += 1;
    } else if (body.kind === "tool") {
      if (READS.test(body.name)) counts.reads += 1;
      else counts.commands += 1;
    } else if (body.kind === "search") counts.searches += 1;
    else if (body.kind === "file_change") for (const file of body.files) edited.add(file.path);
  }
  counts.edits = edited.size;
  return counts;
}

/** What a tool call was about, in a few words: the path or query it was given. */
export function toolSubject(input: string): string {
  const text = input.trim();
  if (!text.startsWith("{")) return text.split("\n", 1)[0]!.slice(0, 160);
  try {
    const value = JSON.parse(text) as Record<string, unknown>;
    for (const key of ["path", "file_path", "file", "pattern", "query", "url", "command"]) {
      const found = value[key];
      if (typeof found === "string" && found) return found.slice(0, 160);
    }
  } catch {
    // Shown as it came.
  }
  return text.slice(0, 160);
}

export function fileName(path: string) {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return at === -1 ? path : path.slice(at + 1);
}

export function fileFolder(path: string) {
  const at = path.lastIndexOf("/");
  return at <= 0 ? "" : path.slice(0, at + 1);
}

export function extension(path: string) {
  const name = fileName(path);
  const at = name.lastIndexOf(".");
  return at <= 0 ? name.toLowerCase() : name.slice(at + 1).toLowerCase();
}

export type DiffLine = {
  kind: "add" | "remove" | "context" | "hunk";
  text: string;
  old: number | null;
  new: number | null;
};

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/u;

/** A unified diff as numbered lines; file headers drop out, hunks keep their place. */
export function parseDiff(diff: string, limit = Infinity): { lines: DiffLine[]; more: number } {
  const lines: DiffLine[] = [];
  let old = 1;
  let next = 1;
  let more = 0;
  const raws = diff.split("\n");
  while (raws.at(-1) === "") raws.pop();
  for (const raw of raws) {
    if (
      raw.startsWith("+++") ||
      raw.startsWith("---") ||
      raw.startsWith("diff ") ||
      raw.startsWith("index ") ||
      raw.startsWith("\\ No newline")
    )
      continue;
    if (lines.length >= limit) {
      more += 1;
      continue;
    }
    const hunk = HUNK.exec(raw);
    if (hunk) {
      old = Number(hunk[1]);
      next = Number(hunk[2]);
      lines.push({ kind: "hunk", text: hunk[3]!.trim(), old: null, new: null });
    } else if (raw.startsWith("+")) {
      lines.push({ kind: "add", text: raw.slice(1), old: null, new: next++ });
    } else if (raw.startsWith("-")) {
      lines.push({ kind: "remove", text: raw.slice(1), old: old++, new: null });
    } else {
      lines.push({ kind: "context", text: raw.slice(1), old: old++, new: next++ });
    }
  }
  return { lines, more };
}

/** How long something took, the way a person says it. */
export function duration(ms: number | null) {
  if (ms === null || !Number.isFinite(ms) || ms < 0) return "";
  if (ms < 1000) return `${Math.max(1, Math.round(ms))} ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds < 10 ? seconds.toFixed(1) : Math.round(seconds)} s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes} min ${Math.round(seconds % 60)} s`;
}
