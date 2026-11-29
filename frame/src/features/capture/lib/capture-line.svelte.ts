import { CaptureReader, captureTask } from "$domain/tasks";
import type {
  CaptureContext,
  CapturePrefill,
  CaptureSpan,
  ResourceError,
} from "$shared/ipc/bindings";
import { cleanSpans, literal, localDay, pick, tokenBefore, type CaptureReading } from "./tokens";

/** Where a capture stands. Only `saved` says the task exists; `unconfirmed` was admitted
 *  and never confirmed, so the words stay. */
export type CaptureStatus =
  | { kind: "idle" }
  | { kind: "saving" }
  | {
      kind: "saved";
      reading: CaptureReading | null;
      typed: string;
      words: string;
      task: Saved | null;
    }
  | { kind: "unconfirmed" }
  | { kind: "failed"; error: ResourceError }
  | { kind: "undone" };

type Saved = { id: string; revision: string };

export type CaptureOptions = {
  /** Today, local, as `YYYY-MM-DD`; injected in tests. */
  today?: () => string;
  /** Takes a saved task back. Absent where the host cannot (the launcher). */
  undo?: (profile: string, task: Saved) => Promise<boolean>;
};

/** Rust refuses a line over this many bytes before reading it. */
const MAX_BYTES = 2000;

const blank = (): CaptureContext => ({ area: null, project: null, page: null, selection: null });

function sharedPrefix(a: string, b: string): number {
  let at = 0;
  while (at < a.length && at < b.length && a[at] === b[at]) at++;
  return at;
}

/**
 * One capture line: the words, Rust's latest reading of them, and the save. Every edit
 * is read at once; a reply for words since changed is dropped by the reader, and until
 * the new one lands only the tokens before the edit stay drawn. Nothing here says a
 * task exists until native has said so.
 */
export class CaptureLine {
  text = $state("");
  notes = $state("");
  notesOpen = $state(false);
  context = $state.raw<CaptureContext>(blank());
  reading = $state.raw<CaptureReading | null>(null);
  /** The words `reading` was made from. */
  readFrom = $state("");
  readError = $state<ResourceError | null>(null);
  status = $state.raw<CaptureStatus>({ kind: "idle" });
  aim = $state(0);
  pickerClosed = $state(false);
  profile = $state<string | null>(null);
  #reader: CaptureReader | null = null;
  #generation = 0;
  readonly today: () => string;
  readonly #undo: CaptureOptions["undo"];

  constructor(options: CaptureOptions = {}) {
    this.today = options.today ?? (() => localDay());
    this.#undo = options.undo;
  }

  get full(): string {
    const notes = this.notes.trim();
    return notes ? `${this.text}\n${notes}` : this.text;
  }

  get saving(): boolean {
    return this.status.kind === "saving";
  }

  get tooLong(): boolean {
    return new TextEncoder().encode(this.full).length > MAX_BYTES;
  }

  /** Tokens to draw now: the reading's, where it still matches the words. */
  get spans(): CaptureSpan[] {
    const reading = this.reading;
    if (!reading) return [];
    const from = this.readFrom.split("\n")[0] ?? "";
    if (from === this.text) return cleanSpans(this.text, reading.spans);
    const kept = sharedPrefix(from, this.text);
    return cleanSpans(this.text, reading.spans).filter((span) => span.end_utf16 <= kept);
  }

  /** Whether the reading answers the words as they are now. */
  get current(): boolean {
    return this.reading !== null && this.readFrom === this.full;
  }

  get ambiguity() {
    if (!this.current || this.pickerClosed) return null;
    return this.reading?.ambiguities.find((one) => one.candidates.length > 1) ?? null;
  }

  /** Starts a fresh line for a profile, seeded from a page when "Make a Task" sent one. */
  begin(profile: string | null, prefill: CapturePrefill | null = null, text = "") {
    this.#generation++;
    this.#reader?.cancel();
    this.profile = profile;
    this.#reader = profile ? new CaptureReader(profile, this.today) : null;
    this.context = prefill?.context ?? blank();
    this.notes = "";
    this.notesOpen = false;
    this.status = { kind: "idle" };
    this.reading = null;
    this.readFrom = "";
    this.readError = null;
    this.set(prefill?.title ?? text);
  }

  /** The profile a task would be added to, changed without losing the words. */
  bind(profile: string | null) {
    if (profile === this.profile) return;
    this.#reader?.cancel();
    this.profile = profile;
    this.#reader = profile ? new CaptureReader(profile, this.today) : null;
    void this.#read();
  }

  /** Words carried in from another mode; a save in flight keeps its own. */
  take(text: string) {
    if (this.saving || text === this.text) return;
    this.set(text);
  }

  end() {
    this.#generation++;
    this.#reader?.cancel();
  }

  set(text: string) {
    this.text = text;
    if (this.status.kind !== "saving" && this.status.kind !== "idle" && text)
      this.status = { kind: "idle" };
    this.pickerClosed = false;
    this.aim = 0;
    void this.#read();
  }

  setNotes(notes: string) {
    this.notes = notes;
    void this.#read();
  }

  openNotes() {
    this.notesOpen = true;
  }

  /** The page stays out of this task. */
  dropSource() {
    this.context = { ...this.context, page: null, selection: null };
    void this.#read();
  }

  async #read() {
    const reader = this.#reader;
    const full = this.full;
    if (!reader || !full.trim()) {
      reader?.cancel();
      this.reading = null;
      this.readFrom = "";
      this.readError = null;
      return;
    }
    if (this.tooLong) {
      reader.cancel();
      this.readError = "invalid";
      return;
    }
    const read = await reader.read(full, this.context);
    if (read === null || reader !== this.#reader) return;
    if (read.ok) {
      this.reading = read.value;
      this.readFrom = full;
      this.readError = null;
    } else {
      this.reading = null;
      this.readFrom = "";
      this.readError = read.error;
    }
  }

  /** Backspace right after a token keeps its words as words. Returns the new caret. */
  untoken(caret: number): number | null {
    const span = tokenBefore(this.text, this.spans, caret);
    if (!span) return null;
    const next = literal(this.text, span);
    this.set(next.text);
    return next.caret;
  }

  tokenAt(caret: number): boolean {
    return tokenBefore(this.text, this.spans, caret) !== null;
  }

  move(by: 1 | -1) {
    const count = this.ambiguity?.candidates.length ?? 0;
    if (count) this.aim = (this.aim + by + count) % count;
  }

  /** Rewrites the ambiguous token to the candidate chosen. Returns the new caret. */
  choose(index = this.aim): number | null {
    const ambiguity = this.ambiguity;
    const candidate = ambiguity?.candidates[index];
    if (!ambiguity || !candidate) return null;
    const area =
      candidate.kind === "project"
        ? ambiguity.candidates.find((one) => one.kind === "area" && one.id === candidate.area)
            ?.label
        : undefined;
    const next = pick(this.text, ambiguity.span, candidate, area);
    this.set(next.text);
    return next.caret;
  }

  closePicker() {
    this.pickerClosed = true;
  }

  /** Saves the line as a task. Resolves true only when native says it was added. */
  async commit(): Promise<boolean> {
    const profile = this.profile;
    const text = this.full;
    if (!profile || this.saving || !text.trim()) return false;
    const generation = this.#generation;
    const reading = this.current ? this.reading : null;
    const typed = this.text;
    this.status = { kind: "saving" };
    let outcome: Awaited<ReturnType<typeof captureTask>>;
    try {
      outcome = await captureTask(profile, text, this.context, this.today());
    } catch {
      outcome = { kind: "refused", error: "unavailable" };
    }
    if (generation !== this.#generation) return false;
    if (outcome.kind === "applied" || outcome.kind === "created" || outcome.kind === "settled") {
      const record =
        outcome.kind === "applied"
          ? outcome.record
          : outcome.kind === "created"
            ? (outcome.records[0] ?? null)
            : null;
      this.status = {
        kind: "saved",
        reading,
        typed,
        words: text,
        task: record ? { id: record.id, revision: record.revision } : null,
      };
      this.#reader?.cancel();
      this.text = "";
      this.notes = "";
      this.notesOpen = false;
      this.context = blank();
      this.reading = null;
      this.readFrom = "";
      this.readError = null;
      return true;
    }
    this.status =
      outcome.kind === "pending"
        ? { kind: "unconfirmed" }
        : { kind: "failed", error: outcome.kind === "refused" ? outcome.error : "unavailable" };
    return false;
  }

  get undoable(): boolean {
    return !!this.#undo && this.status.kind === "saved" && this.status.task !== null;
  }

  async undo(): Promise<boolean> {
    const status = this.status;
    const profile = this.profile;
    if (!this.#undo || !profile || status.kind !== "saved" || !status.task) return false;
    const generation = this.#generation;
    const done = await this.#undo(profile, status.task).catch(() => false);
    if (generation !== this.#generation || this.status !== status) return false;
    if (done) {
      if (!this.text) {
        const [line = "", ...rest] = status.words.split("\n");
        this.notes = rest.join("\n");
        this.notesOpen = rest.length > 0;
        this.set(line);
      }
      this.status = { kind: "undone" };
    }
    return done;
  }
}
