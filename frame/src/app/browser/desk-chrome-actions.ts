import type { DeskTaskAsk } from "$domain/desk-tasks";
import { sessions } from "$domain/sessions";
import { AGENT_GRANT, AGENT_LIMITS, admitProjection, commandId, workSession } from "$domain/work";
import {
  commands,
  type WorkEnvironmentCall,
  type WorkEnvironmentSnapshot,
  type WorkRuntimeIntent,
  type WorkStepFact,
} from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

export type DeskScope = { profile: string; space: string; desk: string };

async function reply(profile: string, call: Parameters<typeof commands.workCall>[1]) {
  const result = await observe(commands.workCall(profile, call), 9000);
  return result.state === "received" &&
    result.value.version === 1 &&
    result.value.profile === profile
    ? result.value.reply
    : null;
}

function environment(profile: string, request: WorkEnvironmentCall) {
  return reply(profile, { kind: "environment", version: 1, request });
}

function inScope(snapshot: WorkEnvironmentSnapshot, who: DeskScope) {
  return (
    snapshot.profile === who.profile &&
    snapshot.space === who.space &&
    snapshot.id === who.desk &&
    snapshot.lifecycle === "active"
  );
}

export function placeBrowserTab(who: DeskScope, area: string, tab: string, current: () => boolean) {
  let request: Extract<WorkEnvironmentCall, { kind: "command" }> | null = null;
  return async () => {
    if (!request) {
      const read = await environment(who.profile, { kind: "read_selected", id: who.desk });
      if (read?.kind !== "environment" || read.reply.kind !== "snapshot" || !current())
        return false;
      const snapshot = read.reply.snapshot;
      if (!inScope(snapshot, who) || !snapshot.areas.some((row) => row.id === area)) return false;
      const existing = browserElement(snapshot);
      if (existing?.area === area) return true;
      request = {
        kind: "command",
        command: commandId(),
        intent: {
          kind: "edit",
          id: who.desk,
          expected: snapshot.revision,
          edit: existing
            ? { kind: "assign_area", element: existing.id, area }
            : { kind: "add", reference: { kind: "browser", tab }, area },
        },
      };
    }
    if (!current()) return false;
    const saved = await environment(who.profile, request);
    if (saved?.kind === "error" && saved.error === "conflict") request = null;
    return (
      saved?.kind === "environment" &&
      saved.reply.kind === "applied" &&
      saved.reply.command === request?.command &&
      inScope(saved.reply.snapshot, who) &&
      browserElement(saved.reply.snapshot)?.area === area
    );
  };

  function browserElement(snapshot: WorkEnvironmentSnapshot) {
    return snapshot.elements.find(
      (element) => element.reference.kind === "browser" && element.reference.tab === tab,
    );
  }
}

export function workAskIntent(
  step: Pick<WorkStepFact, "id" | "status" | "kind">,
  execution: string,
  option: string,
): WorkRuntimeIntent | null {
  if (step.status !== "running") return null;
  const kind = step.kind;
  if (kind.kind === "ask") {
    if (kind.answer || !kind.options.includes(option)) return null;
    return { kind: "answer_step", execution, step: step.id, answer: option };
  }
  if (
    kind.kind !== "confirm" &&
    kind.kind !== "write_file" &&
    kind.kind !== "edit_file" &&
    kind.kind !== "move_file" &&
    kind.kind !== "delete_file" &&
    kind.kind !== "run_command"
  )
    return null;
  switch (option) {
    case "approve":
    case "allow":
      return { kind: "approve_step", execution, step: step.id, approve: true };
    case "allow_run":
      return kind.kind === "confirm"
        ? { kind: "approve_step", execution, step: step.id, approve: true, for_run: true }
        : null;
    case "decline":
    case "deny":
      return { kind: "approve_step", execution, step: step.id, approve: false };
    default:
      return null;
  }
}

export async function answerTaskAsk(
  who: DeskScope,
  ask: DeskTaskAsk,
  option: string | null,
  current: () => boolean,
) {
  if (!current()) return false;
  if (ask.kind === "session") {
    const source = sessions.source;
    if (!source || !ask.ask.options.some((choice) => choice.id === option) || option === null)
      return false;
    const tile = source.tiles(who.profile, who.desk).find((tile) => tile.id === ask.session);
    return (
      tile?.ask?.id === ask.ask.id &&
      tile.ask.options.some((choice) => choice.id === option) &&
      (await source.answer(ask.session, ask.ask.id, option))
    );
  }
  if (ask.kind === "work" && !ask.options.some((choice) => choice.id === option)) return false;
  const work = ask.objective;
  const read = await reply(who.profile, {
    kind: "query",
    request: { version: 1, query: { kind: "projection", work } },
  });
  if (
    read?.kind !== "projection" ||
    !admitProjection(read.projection, who.profile, work, null) ||
    !current()
  )
    return false;
  const { work: snapshot, executions, interrupted } = read.projection;
  const last = executions.at(-1);
  if (!last || interrupted.includes(last.id)) return false;
  const command = { version: 1, work, expected_revision: snapshot.revision, command: commandId() };
  if (ask.kind === "failed") {
    if (option !== null || last.status !== "failed") return false;
    const result = await workSession(who.profile).operations.begin(
      {
        kind: "run",
        command: {
          ...command,
          intent: { kind: "begin_agent", grant: AGENT_GRANT, limits: AGENT_LIMITS },
        },
      },
      who.desk,
    );
    return (
      result?.state.kind === "pending" ||
      (result?.state.kind === "settled" && result.state.response.reply.kind === "projection")
    );
  }
  if (option === null || last.status !== "running") return false;
  const step = last.steps?.find((item) => item.id === ask.step);
  if (!step) return false;
  const selected = ask.options.find((choice) => choice.id === option);
  const intent = workAskIntent(
    step,
    last.id,
    step.kind.kind === "ask" && selected && !step.kind.options.includes(option)
      ? selected.label
      : option,
  );
  if (!intent) return false;
  const result = await reply(who.profile, { kind: "execute", command: { ...command, intent } });
  return (
    result?.kind === "projection" &&
    admitProjection(result.projection, who.profile, work, read.projection)
  );
}
