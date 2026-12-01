import { commands } from "$shared/ipc/bindings";
import type { WorkEnvironmentElement, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";
import { admitProjection } from "$domain/work";
import { emptyObject, resourceCall } from "$domain/resources";
import { summarize } from "./projection";

export async function readRun(profile: string, id: string, signal: AbortSignal) {
  const read = await observe(
    Promise.resolve().then(() =>
      commands.workCall(profile, {
        kind: "query",
        request: { version: 1, query: { kind: "projection", work: id } },
      }),
    ),
    9000,
    signal,
  );
  if (
    read.state !== "received" ||
    read.value.profile !== profile ||
    read.value.version !== 1 ||
    read.value.reply.kind !== "projection"
  )
    return null;
  const p = read.value.reply.projection;
  if (!admitProjection(p, profile, id, null)) return null;
  const live = p.executions.some(
    (e) =>
      ["approved", "running", "cancel_requested"].includes(e.status) &&
      !p.interrupted.includes(e.id),
  );
  const [human, activity] = await Promise.all([
    live
      ? observe(
          Promise.resolve().then(() => commands.workHumanPages(profile, id)),
          9000,
          signal,
        )
      : null,
    p.executions.length
      ? observe(
          Promise.resolve().then(() => commands.workActivity(profile, id)),
          9000,
          signal,
        )
      : null,
  ]);
  const held =
    human?.state === "received" &&
    human.value.version === 1 &&
    human.value.profile === profile &&
    human.value.work === id &&
    !human.value.error &&
    !!human.value.pages?.some((page) => page.phase === "waiting_for_human");
  const pages =
    activity?.state === "received" &&
    activity.value.version === 1 &&
    activity.value.profile === profile &&
    activity.value.work === id &&
    !activity.value.error
      ? (activity.value.pages ?? [])
      : [];
  return summarize(p, held, pages);
}

export async function emptyLegacy(snapshot: WorkEnvironmentSnapshot, signal: AbortSignal) {
  const empty = new Set<string>();
  for (const e of snapshot.elements) {
    if (signal.aborted) break;
    if (
      e.area === null &&
      (e.reference.kind === "desk_resource" || e.reference.kind === "resource") &&
      (await emptyBlock(snapshot.profile, e, signal))
    )
      empty.add(e.id);
  }
  return empty;
}

async function emptyBlock(profile: string, element: WorkEnvironmentElement, signal: AbortSignal) {
  const ref = element.reference;
  if (ref.kind !== "desk_resource" && ref.kind !== "resource") return false;
  if (ref.resource_kind === "note") return emptyNote(profile, ref.resource, signal);
  const reply = await resourceCall(profile, { kind: "get", id: ref.resource }, signal);
  if (
    reply.kind === "error" &&
    reply.error === "not_found" &&
    ref.kind === "resource" &&
    !signal.aborted
  )
    return emptyNote(profile, ref.resource, signal);
  return (
    reply.kind === "record" &&
    reply.record.id === ref.resource &&
    !reply.record.trashed &&
    reply.record.draft.content.kind === "object" &&
    emptyObject(reply.record.draft.content.object.data)
  );
}

async function emptyNote(profile: string, resource: string, signal: AbortSignal) {
  const reply = await observe(
    Promise.resolve().then(() => commands.noteCall(profile, { kind: "get", id: resource })),
    9000,
    signal,
  );
  if (
    reply.state !== "received" ||
    reply.value.profile !== profile ||
    reply.value.response.kind !== "record"
  )
    return false;
  const { summary, markdown } = reply.value.response.record;
  return (
    summary.id === resource &&
    !summary.trashed &&
    typeof markdown === "string" &&
    markdown.replace(/^#{1,6}\s*$/gmu, "").trim() === ""
  );
}
