import type {
  ResourceRecord_Serialize as ResourceRecord,
  WorkEnvironmentSnapshot,
  WorkRuntimeProjection,
  WorkPageV1,
  WorkModelFaultV1,
} from "$shared/ipc/bindings";
import { pageFrameUrl, recordMediaUrl } from "$domain/resources";
import type { SessionTile } from "$domain/sessions";
import * as m from "$shared/i18n/messages";
import type { DeskTask, DeskTaskAgent, DeskTaskAsk, DeskTaskState } from "./model";

const digits = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
function time(id: string | undefined) {
  if (!id || !/^[0-7][0-9A-HJKMNP-TV-Z]{25}$/u.test(id)) return 0;
  let value = 0;
  for (const c of id.slice(0, 10)) value = value * 32 + digits.indexOf(c);
  return value;
}

function line(text: string | null | undefined, limit = 80) {
  return [...(text ?? "").replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").trim()].slice(0, limit).join("");
}

const faultLine: Partial<Record<WorkModelFaultV1, () => string>> = {
  missing_key: m.work_fault_missing_key,
  key_refused: m.work_fault_key_refused,
  provider_credit: m.work_fault_provider_credit,
  plan_limit: m.work_fault_plan_limit,
  hosted_usage: m.work_fault_hosted_usage,
  plan_required: m.work_fault_plan_required,
  billing_review: m.work_fault_billing_review,
  free_usage_paused: m.work_fault_free_usage_paused,
  hosted_busy: m.work_fault_hosted_busy,
  hosted_paused: m.work_fault_hosted_paused,
  signed_out: m.work_fault_signed_out,
  rate_limited: m.ai_fault_rate_limit,
  provider_down: m.ai_fault_provider_down,
};

export function summarize(p: WorkRuntimeProjection, held: boolean, pages: readonly WorkPageV1[]) {
  const first = p.executions[0];
  const last = p.executions.at(-1);
  const live = p.executions.filter(
    (e) =>
      ["approved", "running", "cancel_requested"].includes(e.status) &&
      !p.interrupted.includes(e.id),
  );
  const objective = p.work.id;
  let ask: DeskTaskAsk | null = null;
  for (const run of live) {
    for (const step of run.steps ?? []) {
      if (step.status !== "running") continue;
      const k = step.kind;
      if (k.kind === "ask" && !k.answer) {
        ask = {
          kind: "work",
          objective,
          step: step.id,
          text: k.prompt,
          options: k.options.map((label, i) => ({
            id: label,
            label,
            tone: i === 0 ? "primary" : "neutral",
          })),
        };
      } else if (k.kind === "confirm" && !k.confirm.decision) {
        ask = {
          kind: "work",
          objective,
          step: step.id,
          text: k.confirm.headline,
          options: [
            { id: "approved", label: m.work_draft_approve(), tone: "primary" },
            { id: "declined", label: m.work_ask_not_now(), tone: "neutral" },
          ],
        };
      }
      if (ask) break;
    }
    if (ask) break;
  }
  const failed =
    last &&
    (last.status === "failed" || last.status === "interrupted" || p.interrupted.includes(last.id));
  if (failed && !ask) {
    const step = last.steps?.findLast((s) => s.model_fault || s.status === "failed");
    const reason = step?.model_fault && faultLine[step.model_fault]?.();
    ask = {
      kind: "failed",
      objective,
      text: line(reason || step?.note, 60) || m.desk_run_failed(),
    };
  }
  const needs =
    !!ask ||
    (live.length ? held : p.work.status === "needs_input" || last?.status === "needs_review");
  const page = pages.findLast((p) => p.frame);
  const artifacts = last?.artifacts ?? [];
  let picture: string | null = null;
  for (const artifact of artifacts) {
    const data = artifact.data;
    const media =
      data.subjects?.find((s) => s.record_media)?.record_media ??
      (data.kind === "list" ? data.items.find((item) => item.record_media)?.record_media : null) ??
      (data.kind === "sheet"
        ? data.rows.find((row) => row.entity?.record_media)?.entity?.record_media
        : null);
    if (media && media.profile === p.work.profile) picture = recordMediaUrl(media);
  }
  const request = first?.spec.request?.trim() || p.work.objective.trim();
  const at = Math.max(time(objective), time(last?.id), ...artifacts.map((a) => time(a.id)));
  return {
    objective,
    revision: p.work.revision,
    started: time(first?.id) || time(objective),
    at,
    state: needs ? "needs_you" : live.length ? "running" : "todo",
    ask,
    execution: last?.id,
    completed: last?.status === "completed" ? at : null,
    firstTitle: line(first?.title, 120),
    request: request.length <= 256 ? request : null,
    title: line(p.executions.findLast((e) => e.title?.trim())?.title || request, 120),
    line: line(
      ask?.text ||
        (live.length
          ? live.at(-1)?.steps?.findLast((s) => s.note)?.note
          : (artifacts.at(-1)?.title ?? last?.title)),
    ),
    frame: page?.frame ? pageFrameUrl(page.attempt, page.step, page.frame.generation) : null,
    picture,
  };
}
export type Run = ReturnType<typeof summarize>;

export function taskInfo(record: ResourceRecord) {
  const content = record.draft.content;
  if (record.trashed || content.kind !== "task") return null;
  return {
    revision: record.revision,
    title: record.draft.title,
    status: content.status,
    due: content.due_date ? { date: content.due_date, time: content.due_time ?? null } : null,
    updated: Number(record.updated_at) * 1000,
    completedAt: content.details?.completed_at ?? null,
  };
}
export type TaskInfo = NonNullable<ReturnType<typeof taskInfo>>;

export function projectTasks(
  snapshot: WorkEnvironmentSnapshot,
  records: ReadonlyMap<string, TaskInfo>,
  runs: ReadonlyMap<string, Run>,
  tiles: readonly SessionTile[],
  seen: (area: string) => number,
  links: ReadonlyMap<string, string>,
): DeskTask[] {
  return snapshot.areas.map((area) => {
    const task = area.task ? records.get(area.task) : undefined;
    const members = snapshot.elements.filter((e) => e.area === area.id);
    const lanes = members.flatMap((e) => {
      const run = e.reference.kind === "objective" && runs.get(e.reference.objective);
      return run ? [run] : [];
    });
    const providers = tiles.filter((t) => t.area === area.id);
    const agents: (DeskTaskAgent & { started: number })[] = [
      ...lanes.map((r) => ({
        id: r.objective,
        agent: "zephium" as const,
        seed: r.objective,
        started: r.started,
        lit: r.completed !== null && r.completed > seen(area.id),
        asking: r.state === "needs_you",
      })),
      ...providers.map((t) => ({
        id: t.id,
        agent: t.agent,
        started: t.startedAt,
        lit: t.lit,
        asking: !!t.ask,
      })),
    ];
    agents.sort((a, b) => a.started - b.started);
    const asks = [
      ...lanes.flatMap((r) => (r.ask ? [{ at: r.started, ask: r.ask }] : [])),
      ...providers.flatMap((t) =>
        t.ask
          ? [{ at: t.startedAt, ask: { kind: "session" as const, session: t.id, ask: t.ask } }]
          : [],
      ),
    ];
    asks.sort((a, b) => a.at - b.at);
    const ask = (asks.find((item) => item.ask.kind !== "failed") ?? asks[0])?.ask ?? null;
    const latest = lanes.sort((a, b) => b.at - a.at)[0];
    const latestTile = providers.sort((a, b) => b.updatedAt - a.updatedAt)[0];
    const needs =
      lanes.some((r) => r.state === "needs_you") ||
      providers.some((t) => ["needs_you", "failed"].includes(t.state));
    const running =
      lanes.some((r) => r.state === "running") ||
      providers.some((t) => ["starting", "working"].includes(t.state));
    const state: DeskTaskState = needs
      ? "needs_you"
      : running
        ? "running"
        : task?.status === "done"
          ? "done"
          : task?.status === "blocked"
            ? "waiting"
            : "todo";
    const latestAt = Math.max(latest?.at ?? 0, latestTile?.updatedAt ?? 0);
    const finished =
      latestAt > seen(area.id) &&
      (latestTile && latestTile.updatedAt >= (latest?.at ?? 0)
        ? latestTile.state === "done"
        : latest?.completed != null && latest.completed > seen(area.id));
    const active = needs || running ? lanes.find((r) => r.state === state) : null;
    const tile = providers.find((t) =>
      state === "needs_you"
        ? t.state === "failed" || t.state === "needs_you"
        : t.state === "working" || t.state === "starting",
    );
    return {
      area: area.id,
      task: area.task ?? null,
      title: task?.title ?? area.title,
      state,
      finished,
      due: task?.due ?? null,
      agents,
      ask,
      line:
        line(
          (ask?.kind === "session" ? ask.ask.text : ask?.text) ||
            active?.line ||
            tile?.reason ||
            tile?.tail.at(-1)?.text ||
            (finished
              ? latestTile && latestTile.updatedAt >= (latest?.at ?? 0)
                ? latestTile.tail.at(-1)?.text
                : latest?.line
              : ""),
        ) || null,
      picture:
        lanes.find((r) => r.frame)?.frame ??
        members.map((e) => links.get(e.id)).find(Boolean) ??
        lanes.find((r) => r.picture)?.picture ??
        null,
      activity: Math.max(latestAt, task?.updated || time(area.id)),
      completedAt: task?.completedAt ?? null,
    };
  });
}

const order = { needs_you: 0, running: 1, waiting: 2, todo: 3, done: 4 };
export function orderTasks(rows: DeskTask[]) {
  return rows.sort((a, b) => order[a.state] - order[b.state] || b.activity - a.activity);
}
