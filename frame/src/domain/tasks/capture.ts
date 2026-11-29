import { commands } from "$shared/ipc/bindings";
import type {
  CaptureContext,
  CaptureParseV1,
  CaptureReading_Serialize as CaptureReading,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";
import { write, type Outcome } from "./task-intents";
import type { Read } from "./transport";
import { localDay } from "./day";

const PARSE_DEADLINE_MS = 2000;

const emptyContext = (): CaptureContext => ({
  area: null,
  project: null,
  page: null,
  selection: null,
});

/** Rust's one reading of a capture line: the title, its home, owner, date and repeat, and
 *  the spans that said so. Nothing is written. */
export async function parseCapture(
  profile: string,
  input: CaptureParseV1,
  signal?: AbortSignal,
): Promise<Read<CaptureReading>> {
  const result = await observe(
    Promise.resolve().then(() => commands.captureParse(profile, input)),
    PARSE_DEADLINE_MS,
    signal,
  );
  if (result.state !== "received") return { ok: false, error: "unavailable" };
  const reply = result.value;
  if (reply?.status === "error") return { ok: false, error: reply.error };
  const reading = reply?.status === "ok" ? reply.data : null;
  if (
    typeof reading !== "object" ||
    reading === null ||
    typeof reading.title !== "string" ||
    !Array.isArray(reading.spans) ||
    !Array.isArray(reading.ambiguities)
  )
    return { ok: false, error: "unavailable" };
  return { ok: true, value: reading };
}

/** Reads a line as it is typed. Each read supersedes the last: an earlier reply arriving
 *  late is dropped by its sequence. */
export class CaptureReader {
  #sequence = 0;
  constructor(
    readonly profile: string,
    readonly today: () => string = localDay,
  ) {}

  async read(text: string, context: CaptureContext = emptyContext()) {
    const sequence = ++this.#sequence;
    const read = await parseCapture(this.profile, {
      text,
      today: this.today(),
      now: String(Date.now()),
      context,
    });
    return sequence === this.#sequence ? read : null;
  }

  /** Drops whatever is still on its way. */
  cancel() {
    this.#sequence++;
  }
}

/** Captures a line as a task; Rust parses it once more and files it. */
export function captureTask(
  profile: string,
  text: string,
  context: CaptureContext = emptyContext(),
  today: string = localDay(),
): Promise<Outcome> {
  return write(profile, {
    kind: "capture_task",
    text,
    today,
    now: String(Date.now()),
    context,
  });
}
