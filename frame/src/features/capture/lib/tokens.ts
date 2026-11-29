import type {
  CaptureContext,
  CaptureReading_Serialize as CaptureReading,
  CaptureSpan,
  HomeCandidate,
  Repeat,
  SpanKind,
} from "$shared/ipc/bindings";

export type { CaptureReading };

/** A run of the line as typed: plain words, or what Rust read a token as. */
export type Segment = { text: string; kind: SpanKind | null; start: number; end: number };

/** Rust's spans over the line, in order, inside it and never overlapping. A reading
 *  for other words, or a malformed one, draws nothing rather than the wrong thing. */
export function cleanSpans(text: string, spans: readonly CaptureSpan[]): CaptureSpan[] {
  const kept: CaptureSpan[] = [];
  let reached = 0;
  for (const span of [...spans].sort((a, b) => a.start_utf16 - b.start_utf16)) {
    const { start_utf16: start, end_utf16: end } = span;
    if (!Number.isInteger(start) || !Number.isInteger(end)) continue;
    if (start < reached || end <= start || end > text.length) continue;
    kept.push(span);
    reached = end;
  }
  return kept;
}

/** The line cut where Rust read tokens, so the layer can draw them under the words. */
export function segments(text: string, spans: readonly CaptureSpan[]): Segment[] {
  const out: Segment[] = [];
  let at = 0;
  for (const span of cleanSpans(text, spans)) {
    if (span.start_utf16 > at)
      out.push({
        text: text.slice(at, span.start_utf16),
        kind: null,
        start: at,
        end: span.start_utf16,
      });
    out.push({
      text: text.slice(span.start_utf16, span.end_utf16),
      kind: span.kind,
      start: span.start_utf16,
      end: span.end_utf16,
    });
    at = span.end_utf16;
  }
  if (at < text.length) out.push({ text: text.slice(at), kind: null, start: at, end: text.length });
  return out;
}

/** The token a caret sits right after, which Backspace first turns back into words. */
export function tokenBefore(
  text: string,
  spans: readonly CaptureSpan[],
  caret: number,
): CaptureSpan | null {
  return cleanSpans(text, spans).find((span) => span.end_utf16 === caret) ?? null;
}

/** Quotes a token so Rust keeps it as words. Returns the new line and where the caret goes. */
export function literal(text: string, span: CaptureSpan): { text: string; caret: number } {
  const words = text.slice(span.start_utf16, span.end_utf16).replaceAll('"', "");
  const next = `${text.slice(0, span.start_utf16)}"${words}"${text.slice(span.end_utf16)}`;
  return { text: next, caret: span.start_utf16 + words.length + 2 };
}

const quoted = (label: string) => {
  const plain = label.replaceAll('"', "").replaceAll("/", " ").trim();
  return /\s/u.test(plain) ? `"${plain}"` : plain;
};

/** Rewrites an ambiguous `#` token to the one name picked, so the line still says it. */
export function pick(
  text: string,
  span: CaptureSpan,
  candidate: HomeCandidate,
  areaLabel?: string,
): { text: string; caret: number } {
  const token =
    candidate.kind === "project" && areaLabel
      ? `#${quoted(areaLabel)}/${quoted(candidate.label)}`
      : `#${quoted(candidate.label)}`;
  const next = `${text.slice(0, span.start_utf16)}${token}${text.slice(span.end_utf16)}`;
  return { text: next, caret: span.start_utf16 + token.length };
}

/** The home a token named, in the words it was typed: Rust's reading carries only ids. */
export function homeWords(text: string, spans: readonly CaptureSpan[]): string | null {
  const span = cleanSpans(text, spans).find((one) => one.kind === "project" || one.kind === "area");
  if (!span) return null;
  const typed = text.slice(span.start_utf16 + 1, span.end_utf16);
  const last = typed.includes("/") ? typed.slice(typed.lastIndexOf("/") + 1) : typed;
  const words = last.replaceAll('"', "").replace(/[-_]+/gu, " ").trim();
  return words || null;
}

/** Words the reading is drawn with; supplied so this stays free of the catalog. */
export type ReadingWords = {
  inbox: string;
  today: string;
  tomorrow: string;
  priority: Record<"urgent" | "high" | "medium" | "low", string>;
  you: string;
  both: (agent: string) => string;
  chooseAgent: string;
  agent: (provider: string) => string;
  repeat: (repeat: Repeat) => string;
  date: (iso: string) => string;
};

/** Today on this computer's clock, as Rust reads dates: `YYYY-MM-DD`. */
export function localDay(now = new Date()): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

const addDays = (iso: string, days: number) => {
  const date = new Date(`${iso}T12:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
};

/** "YouTube · Tomorrow 9:00 · High · Codex": what the line will be saved as. */
export function readingParts(
  reading: CaptureReading,
  typed: string,
  today: string,
  words: ReadingWords,
): string[] {
  const parts: string[] = [];
  parts.push(reading.area ? (homeWords(typed, reading.spans) ?? words.inbox) : words.inbox);
  if (reading.date) {
    const day =
      reading.date === today
        ? words.today
        : reading.date === addDays(today, 1)
          ? words.tomorrow
          : words.date(reading.date);
    parts.push(reading.time ? `${day} ${reading.time}` : day);
  } else if (reading.time) parts.push(reading.time);
  if (reading.repeat) parts.push(words.repeat(reading.repeat));
  if (reading.priority !== "none") parts.push(words.priority[reading.priority]);
  if (reading.agent === "needs_agent") parts.push(words.chooseAgent);
  else if (reading.agent) {
    const name = words.agent(reading.agent.selected.acp_agent ?? reading.agent.selected.provider);
    parts.push(reading.owner === "both" ? words.both(name) : name);
  }
  return parts;
}

/** The page a capture came from, as a site name and its title; never the address itself. */
export function sourceOf(context: CaptureContext | null): { site: string; title: string } | null {
  const page = context?.page;
  if (!page) return null;
  let site: string;
  try {
    site = new URL(page.url).hostname.replace(/^www\./u, "");
  } catch {
    return null;
  }
  const title = page.title.trim();
  return { site, title: title && title !== page.url ? title : "" };
}
