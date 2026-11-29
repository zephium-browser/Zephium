import { resourceCall } from "$domain/resources";
import type {
  ActivityPage_Serialize as ActivityPage,
  AgentTileV1_Serialize as AgentTile,
  Project_Serialize as Project,
  ProjectSummary_Serialize as ProjectSummary,
  ResourceError,
  ResourceRecord_Serialize as ResourceRecord,
  TaskCounts,
  TaskDetail_Serialize,
  TaskPage_Serialize as TaskPage,
  TaskQuery,
} from "$shared/ipc/bindings";
import type { ResourceCall, ResourceIntent, ResourceResponse } from "$shared/ipc/resource-wire";

export type TaskDetail = TaskDetail_Serialize<AgentTile>;
export type TaskOverview = { projects: ProjectSummary[]; counts: TaskCounts };
/** Why Rust did not answer as asked. `outcome_unknown` means a write may still have landed. */
export type Refusal = ResourceError;
export type Read<T> = { ok: true; value: T } | { ok: false; error: Refusal };

/** What a write came back as. Only `applied`, `project` and `created` are durable. */
export type Written =
  | { kind: "applied"; record: ResourceRecord }
  | { kind: "project"; project: Project }
  | { kind: "created"; records: ResourceRecord[] }
  | { kind: "deferred"; operation: string }
  | { kind: "refused"; error: Refusal };

/** A busy or unanswered write is sent again as the same request, which native settles once. */
const RETRY_DELAYS = [500, 1500, 4000];

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

function refused<T>(response: ResourceResponse): Read<T> {
  return { ok: false, error: response.kind === "error" ? response.error : "unavailable" };
}

function call(profile: string, request: ResourceCall, signal?: AbortSignal) {
  return resourceCall(profile, request, signal);
}

export async function readPage(
  profile: string,
  query: TaskQuery,
  signal?: AbortSignal,
): Promise<Read<TaskPage>> {
  const response = await call(profile, { kind: "list_tasks", query }, signal);
  if (
    response.kind !== "task_page" ||
    !Array.isArray(response.sections) ||
    !response.sections.every((section) => isObject(section) && Array.isArray(section.rows)) ||
    !isObject(response.counts)
  )
    return refused(response);
  return {
    ok: true,
    value: { sections: response.sections, next: response.next ?? null, counts: response.counts },
  };
}

export async function readOverview(
  profile: string,
  today: string,
  signal?: AbortSignal,
): Promise<Read<TaskOverview>> {
  const response = await call(profile, { kind: "task_overview", today }, signal);
  if (
    response.kind !== "task_overview" ||
    !Array.isArray(response.projects) ||
    !isObject(response.counts)
  )
    return refused(response);
  return { ok: true, value: { projects: response.projects, counts: response.counts } };
}

export async function readDetail(
  profile: string,
  id: string,
  signal?: AbortSignal,
): Promise<Read<TaskDetail>> {
  const response = await call(profile, { kind: "get_task", id }, signal);
  if (
    response.kind !== "task_detail" ||
    !isObject(response.detail) ||
    !isObject(response.detail.row) ||
    response.detail.row.id !== id
  )
    return refused(response);
  return { ok: true, value: response.detail };
}

export async function readActivity(
  profile: string,
  task: string,
  before: string | null,
  limit: number,
  signal?: AbortSignal,
): Promise<Read<ActivityPage>> {
  const response = await call(profile, { kind: "task_activity", task, before, limit }, signal);
  if (response.kind !== "task_activity" || !Array.isArray(response.page?.entries))
    return refused(response);
  return { ok: true, value: response.page };
}

export async function readRecord(
  profile: string,
  id: string,
  signal?: AbortSignal,
): Promise<Read<ResourceRecord>> {
  const response = await call(profile, { kind: "get", id }, signal);
  if (response.kind !== "record" || response.record?.id !== id) return refused(response);
  return { ok: true, value: response.record };
}

function written(response: ResourceResponse, request: string): Written {
  switch (response.kind) {
    case "applied":
      return response.request_id === request && isObject(response.record)
        ? { kind: "applied", record: response.record }
        : { kind: "refused", error: "outcome_unknown" };
    case "project_applied":
      return response.request_id === request && isObject(response.project)
        ? { kind: "project", project: response.project }
        : { kind: "refused", error: "outcome_unknown" };
    case "tasks_created":
      return response.request_id === request && Array.isArray(response.records)
        ? { kind: "created", records: response.records }
        : { kind: "refused", error: "outcome_unknown" };
    case "deferred":
      return typeof response.operation === "string" && response.operation
        ? { kind: "deferred", operation: response.operation }
        : { kind: "refused", error: "outcome_unknown" };
    case "error":
      return { kind: "refused", error: response.error };
    default:
      return { kind: "refused", error: "unavailable" };
  }
}

/** One write, retried under the same request id while native is busy or silent.
 *  A durable reply releases native's receipt for it. */
export async function submit(
  profile: string,
  intent: ResourceIntent,
  request: string = crypto.randomUUID(),
): Promise<Written> {
  const command = { version: 1, request_id: request, intent };
  for (let attempt = 0; ; attempt++) {
    const result = written(await call(profile, { kind: "mutate", command }), request);
    const delay = RETRY_DELAYS[attempt];
    if (
      result.kind !== "refused" ||
      delay === undefined ||
      (result.error !== "capacity" && result.error !== "outcome_unknown")
    ) {
      if (result.kind === "applied" || result.kind === "project" || result.kind === "created")
        void call(profile, { kind: "acknowledge", request_id: request });
      return result;
    }
    await new Promise((resolve) => setTimeout(resolve, delay));
  }
}
