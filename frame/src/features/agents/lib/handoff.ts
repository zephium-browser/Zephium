import type { AgentResultRef, HandoffDraft } from "$domain/agent-sessions";

export const RESULT_MIME = "application/x-zephium-agent-result";
const SESSION_MIME = "application/x-zephium-session";
const MAX_TEXT_BYTES = 16 * 1024;
const validId = (value: unknown): value is string =>
  typeof value === "string" && /^[\w.:-]{1,256}$/u.test(value);

export function resultDrop(data: Pick<DataTransfer, "getData">): AgentResultRef | null {
  const raw = data.getData(RESULT_MIME);
  if (!raw) {
    const session = data.getData(SESSION_MIME);
    return validId(session) ? { session } : null;
  }
  if (raw.length > 1024) return null;
  try {
    const { session, item, turn } = JSON.parse(raw) as {
      session?: unknown;
      item?: unknown;
      turn?: unknown;
    };
    if (!validId(session)) return null;
    if (validId(item) && turn === undefined) return { session, source: { kind: "item", item } };
    if (validId(turn) && item === undefined) return { session, source: { kind: "turn", turn } };
  } catch {
    return null;
  }
  return null;
}

export function writeResult(
  data: Pick<DataTransfer, "setData" | "effectAllowed"> | null,
  ref: AgentResultRef,
) {
  if (!data || !ref.source) return;
  const source = ref.source.kind === "item" ? { item: ref.source.item } : { turn: ref.source.turn };
  data.setData(RESULT_MIME, JSON.stringify({ session: ref.session, ...source }));
  data.effectAllowed = "copy";
}

export function acceptsResult(data: DataTransfer | null) {
  return !!data && (data.types.includes(RESULT_MIME) || data.types.includes(SESSION_MIME));
}

export function textHandoff(text: string): HandoffDraft | null {
  const trimmed = text.trim();
  return trimmed.length <= MAX_TEXT_BYTES &&
    trimmed &&
    new TextEncoder().encode(trimmed).length <= MAX_TEXT_BYTES
    ? { kind: "text", text: trimmed }
    : null;
}
