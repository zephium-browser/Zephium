import type {
  FrameResourceReply_Serialize,
  Project_Serialize as Project,
  ProjectSummary_Serialize as ProjectSummary,
  ResourceCall_Deserialize,
  ResourceDraft_Serialize,
  ResourceRecord_Serialize,
  ResourceSummary_Serialize as ResourceSummary,
  SectionKey_Serialize as SectionKey,
  TaskCounts,
  TaskField_Deserialize as TaskField,
  TaskQuery,
  TaskRow_Serialize as TaskRow,
  TaskSection_Serialize as TaskSection,
  TaskState_Deserialize,
  TaskState_Serialize as TaskState,
} from "$shared/ipc/bindings";
import type {
  ResourceCall,
  ResourceDraft,
  ResourceReply,
  ResourceResponse,
} from "$shared/ipc/resource-wire";

type TaskContent = Extract<ResourceDraft_Serialize["content"], { kind: "task" }>;
type Draft = ResourceDraft_Serialize;

/** The day a task is next answerable for, as native places it. */
const dayDue = (task: TaskContent) => {
  const deadline = task.details.deadline ?? null;
  if (deadline === null) return task.due_date;
  return task.due_date === null || deadline < task.due_date ? deadline : task.due_date;
};

/** Older names Rust still reads, as it reads them. */
const stateOf = (value: TaskState_Deserialize, area: string | null): TaskState =>
  value === "open"
    ? area === null
      ? "inbox"
      : "ready"
    : value === "active"
      ? "running"
      : value === "blocked"
        ? "waiting"
        : value;

const bump = (revision: string) => String(BigInt(revision) + 1n);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function holds(draft: Draft, field: TaskField): boolean {
  const task = draft.content as TaskContent;
  switch (field.field) {
    case "title":
      return draft.title === field.value;
    case "description":
      return task.description === field.value;
    case "status":
      return task.status === stateOf(field.value, task.area);
    case "schedule":
      return task.due_date === field.date && (task.due_time ?? null) === field.time;
    case "deadline":
      return (task.details.deadline ?? null) === field.date;
    case "duration":
      return (task.details.duration ?? null) === field.minutes;
    case "home":
      return task.area === field.area && task.project === field.project;
    case "owner":
      return task.owner === (field.owner === "user" ? "you" : field.owner);
    case "next":
      return task.next_action === field.text;
    case "repeat":
      return same(task.repeat, field.value);
    case "reminders":
      return same(task.reminders, field.value);
    case "priority":
      return (task.details.priority ?? "none") === field.value;
    case "steps":
      return same(task.details.steps ?? [], field.value);
    case "pinned":
      return draft.pinned === field.value;
    case "position":
      return (task.sort_key ?? null) === field.sort_key;
  }
}

function finish(task: TaskContent, status: TaskState): TaskContent {
  const closed = status === "done" || status === "cancelled";
  return {
    ...task,
    status,
    completed: status === "done",
    details: {
      ...task.details,
      completed_at: !closed ? null : task.completed ? (task.details.completed_at ?? "200") : "200",
    },
  };
}

function write(draft: Draft, field: TaskField): Draft {
  const task = draft.content as TaskContent;
  const content = (next: TaskContent): Draft => ({ ...draft, content: next });
  const details = (patch: Partial<TaskContent["details"]>) =>
    content({ ...task, details: { ...task.details, ...patch } });
  switch (field.field) {
    case "title":
      return { ...draft, title: field.value };
    case "description":
      return content({ ...task, description: field.value });
    case "status":
      return content(finish(task, stateOf(field.value, task.area)));
    case "schedule":
      return content({ ...task, due_date: field.date, due_time: field.time });
    case "deadline":
      return details({ deadline: field.date });
    case "duration":
      return details({ duration: field.minutes });
    case "home":
      return content({ ...task, area: field.area, project: field.area ? field.project : null });
    case "owner":
      return content({
        ...task,
        owner: field.owner === "user" ? "you" : field.owner,
        agent: field.agent,
      });
    case "next":
      return content({ ...task, next_action: field.text });
    case "repeat":
      return content({ ...task, repeat: field.value });
    case "reminders":
      return content({ ...task, reminders: field.value });
    case "priority":
      return details({ priority: field.value });
    case "steps":
      return details({ steps: field.value });
    case "pinned":
      return { ...draft, pinned: field.value };
    case "position":
      return content({ ...task, sort_key: field.sort_key });
  }
}

/** Mirrors the defaults Rust applies to task fields a stored body may predate, so
 *  a draft written without them lands exactly as native would store it. */
function adoptDraft(draft: ResourceDraft): Draft {
  if (draft.content.kind !== "task") return draft as Draft;
  const task = draft.content;
  const area = task.area ?? null;
  return {
    ...draft,
    content: {
      ...task,
      details: {
        priority: "none",
        steps: [],
        completed_at: null,
        deadline: null,
        duration: null,
        ...task.details,
      },
      status: task.status
        ? stateOf(task.status, area)
        : task.completed
          ? "done"
          : area
            ? "ready"
            : "inbox",
      owner: task.owner === "user" || !task.owner ? "you" : task.owner,
      origin: task.origin ?? "you",
      area,
      project: task.project ?? null,
      agent: task.agent ?? null,
      next_action: task.next_action ?? null,
      repeat: task.repeat ?? null,
      reminders: task.reminders ?? [],
    },
  } as Draft;
}

/** A stored task as Rust holds one, for seeding a test server. */
export function taskRecord(
  id: string,
  title: string,
  shape: Partial<TaskContent> & { pinned?: boolean; trashed?: boolean; revision?: string } = {},
): ResourceRecord_Serialize {
  const { pinned = false, trashed = false, revision = "1", ...task } = shape;
  const area = task.area === undefined ? "area-1" : task.area;
  const status = task.status ?? (area === null ? "inbox" : "ready");
  return {
    id,
    revision,
    created_at: "100",
    updated_at: "100",
    trashed,
    draft: {
      title,
      pinned,
      related: [],
      content: {
        kind: "task",
        details: {},
        description: "",
        completed: status === "done",
        due_date: null,
        due_time: null,
        owner: "you",
        origin: "you",
        project: null,
        agent: null,
        next_action: null,
        repeat: null,
        reminders: [],
        context: null,
        sort_key: null,
        work: null,
        ...task,
        area,
        status,
      },
    },
  };
}

/** A resource handler written on the wire shapes the frame reads, as `commands.resourceCall`. */
export const frameResource =
  (handler: (owner: string, call: ResourceCall) => unknown) =>
  async (owner: string, call: ResourceCall_Deserialize): Promise<FrameResourceReply_Serialize> =>
    (await handler(owner, call as unknown as ResourceCall)) as FrameResourceReply_Serialize;

/** Component-test transport only. Rust persistence is verified separately against real SQLite. */
export function resourceTestServer(profile: string) {
  const records = new Map<string, ResourceRecord_Serialize>();
  const projects = new Map<string, Project>();
  const receipts = new Map<string, ResourceReply>();
  let next = 1;
  const fresh = () => {
    while (
      records.has(String(next).padStart(26, "0")) ||
      projects.has(String(next).padStart(26, "0"))
    )
      next++;
    return String(next++).padStart(26, "0");
  };
  const taskOf = (record: ResourceRecord_Serialize) =>
    record.draft.content.kind === "task" ? record.draft.content : null;
  const summary = (record: ResourceRecord_Serialize): ResourceSummary => {
    const task = taskOf(record);
    return {
      id: record.id,
      revision: record.revision,
      title: record.draft.title,
      pinned: record.draft.pinned,
      updated_at: record.updated_at,
      completed: task?.completed ?? null,
      due_date: task?.due_date ?? null,
      due_time: task?.due_time ?? null,
      status: task?.status ?? null,
      owner: task?.owner ?? null,
      origin: task?.origin ?? null,
      context: task?.context ?? null,
      sort_key: task?.sort_key ?? null,
      work: task?.work ?? null,
    };
  };
  const row = (record: ResourceRecord_Serialize): TaskRow => {
    const task = taskOf(record)!;
    const steps = task.details.steps ?? [];
    const project = task.project ? projects.get(task.project) : undefined;
    return {
      id: record.id,
      revision: record.revision,
      title: record.draft.title,
      status: task.status,
      owner: task.owner,
      agent: null,
      area: task.area,
      project: project ? { id: project.id, title: project.title } : null,
      priority: task.details.priority ?? "none",
      due_date: task.due_date,
      due_time: task.due_time ?? null,
      deadline: task.details.deadline ?? null,
      repeat: task.repeat !== null,
      reminder: task.reminders.length > 0,
      next_action: task.next_action,
      steps: [steps.filter((step) => step.completed).length, steps.length],
      github: null,
      live: null,
      done_by: task.completed ? "you" : null,
      completed_at: task.details.completed_at ?? null,
      updated_at: record.updated_at,
      sort_key: task.sort_key ?? null,
    };
  };
  const tasks = () => [...records.values()].filter((record) => taskOf(record) !== null);
  const live = () => tasks().filter((record) => !record.trashed);
  const open = () => live().filter((record) => !taskOf(record)!.completed);
  const personal = (record: ResourceRecord_Serialize) => taskOf(record)!.owner !== "agent";
  const counts = (today: string): TaskCounts => {
    const due = (record: ResourceRecord_Serialize) => dayDue(taskOf(record)!);
    const state = (status: TaskState) =>
      live().filter((record) => taskOf(record)!.status === status).length;
    return {
      inbox: state("inbox"),
      today: open().filter((r) => personal(r) && due(r) === today).length,
      overdue: open().filter((r) => personal(r) && due(r) !== null && due(r)! < today).length,
      needs_you: state("needs_you"),
      running: state("running"),
      upcoming: open().filter((r) => due(r) !== null && due(r)! > today).length,
    };
  };
  const summaries = (): ProjectSummary[] =>
    [...projects.values()].map((project) => {
      const mine = live().filter((record) => taskOf(record)!.project === project.id);
      const count = (status: TaskState) =>
        mine.filter((record) => taskOf(record)!.status === status).length;
      return {
        project: structuredClone(project),
        open: mine.filter((record) => {
          const status = taskOf(record)!.status;
          return status !== "done" && status !== "cancelled";
        }).length,
        done: count("done"),
        needs_you: count("needs_you"),
        running: count("running"),
      };
    });

  const manual = (a: ResourceRecord_Serialize, b: ResourceRecord_Serialize) => {
    const left = taskOf(a)!;
    const right = taskOf(b)!;
    return (
      Number(b.draft.pinned) - Number(a.draft.pinned) ||
      (left.sort_key ?? "~").localeCompare(right.sort_key ?? "~") ||
      (dayDue(left) ?? "9999-12-31").localeCompare(dayDue(right) ?? "9999-12-31") ||
      (left.due_time ?? "24:00").localeCompare(right.due_time ?? "24:00") ||
      a.id.localeCompare(b.id)
    );
  };
  const finished = (a: ResourceRecord_Serialize, b: ResourceRecord_Serialize) =>
    Number(taskOf(b)!.details.completed_at ?? "0") -
      Number(taskOf(a)!.details.completed_at ?? "0") || a.id.localeCompare(b.id);

  /** Rust's sections for a view, every row of each; a page is cut from them by offset. */
  function sectionsOf(query: TaskQuery): { key: SectionKey; rows: ResourceRecord_Serialize[] }[] {
    const search = query.search.trim().toLowerCase();
    const base = tasks().filter((record) => {
      const task = taskOf(record)!;
      if (record.trashed !== (query.view === "trash")) return false;
      if (query.area && task.area !== query.area) return false;
      if (query.project && task.project !== query.project) return false;
      return !search || `${record.draft.title}\n${task.description}`.toLowerCase().includes(search);
    });
    const where = (test: (task: TaskContent) => boolean) =>
      base.filter((record) => test(taskOf(record)!));
    const view = query.view;
    if (view === "today")
      return [
        {
          key: "overdue",
          rows: where(
            (t) => !t.completed && t.owner !== "agent" && (dayDue(t) ?? "~") < query.today,
          ),
        },
        {
          key: "today",
          rows: where((t) => !t.completed && t.owner !== "agent" && dayDue(t) === query.today),
        },
        {
          key: "ready",
          rows: where(
            (t) =>
              !t.completed && t.owner !== "agent" && dayDue(t) === null && t.status === "ready",
          ).slice(0, 10),
        },
      ];
    if (typeof view === "object") {
      const days = new Map<string, ResourceRecord_Serialize[]>();
      for (const record of where((t) => !t.completed && (dayDue(t) ?? "") >= query.today))
        days.set(dayDue(taskOf(record)!)!, [...(days.get(dayDue(taskOf(record)!)!) ?? []), record]);
      return [...days.keys()].sort().map((day) => ({ key: { day }, rows: days.get(day)! }));
    }
    if (view === "area" || view === "project" || view === "agent_work") {
      const order: TaskState[] = ["needs_you", "running", "ready", "waiting", "done", "cancelled"];
      return order.map((state) => ({
        key: { state },
        rows: where((t) => t.status === state && (view !== "area" || t.project === null)),
      }));
    }
    if (view === "search") {
      const areas = [...new Set(base.map((record) => taskOf(record)!.area))].sort();
      return areas.map((area) => ({
        key: area === null ? "loose" : { area },
        rows: where((t) => t.area === area),
      }));
    }
    if (view === "inbox")
      return [{ key: { state: "inbox" }, rows: where((t) => t.status === "inbox") }];
    if (view === "done") return [{ key: "done", rows: where((t) => t.status === "done") }];
    return [{ key: "loose", rows: base }];
  }

  function page(query: TaskQuery): ResourceResponse {
    const all = sectionsOf(query).map((section) => ({
      key: section.key,
      rows: section.rows.toSorted(section.key === "done" ? finished : manual),
    }));
    const start = query.after ? Number(query.after) : 0;
    let skipped = 0;
    let taken = 0;
    const sections: TaskSection[] = [];
    for (const section of all) {
      const from = Math.max(0, start - skipped);
      skipped += section.rows.length;
      const rows = section.rows.slice(from, from + query.limit - taken);
      taken += rows.length;
      if (rows.length)
        sections.push({ key: section.key, total: section.rows.length, rows: rows.map(row) });
    }
    const total = all.reduce((sum, section) => sum + section.rows.length, 0);
    return {
      kind: "task_page",
      sections,
      next: start + taken < total ? String(start + taken) : null,
      counts: counts(query.today),
    };
  }

  function mutate(
    request: string,
    intent: Extract<ResourceCall, { kind: "mutate" }>["command"]["intent"],
  ): ResourceResponse {
    const refuse = (error: Extract<ResourceResponse, { kind: "error" }>["error"]) =>
      ({ kind: "error", error }) as const;
    const applied = (record: ResourceRecord_Serialize): ResourceResponse => {
      records.set(record.id, record);
      return {
        kind: "applied",
        request_id: request,
        applied_revision: record.revision,
        record: structuredClone(record),
      };
    };
    const created = (draft: ResourceDraft): ResourceRecord_Serialize => ({
      id: fresh(),
      revision: "1",
      created_at: "100",
      updated_at: "100",
      trashed: false,
      draft: adoptDraft(structuredClone(draft)),
    });
    switch (intent.kind) {
      case "create":
        return applied(created(intent.draft));
      case "create_tasks": {
        const made = intent.drafts.map(created);
        for (const record of made) records.set(record.id, record);
        return { kind: "tasks_created", request_id: request, records: structuredClone(made) };
      }
      case "capture_task":
        return applied(
          created({
            title: intent.text.trim().slice(0, 256),
            pinned: false,
            related: [],
            content: {
              kind: "task",
              details: {},
              description: "",
              completed: false,
              due_date: null,
              status: intent.context.area ? "ready" : "inbox",
              owner: "you",
              origin: "capture",
              area: intent.context.area,
              project: intent.context.project,
              agent: null,
              next_action: null,
              repeat: null,
              reminders: [],
              context: intent.context.page,
            },
          }),
        );
      case "update_task": {
        const current = records.get(intent.id);
        const task = current && taskOf(current);
        if (!current || !task) return refuse("not_found");
        if (current.trashed || !(intent.expect ?? []).every((field) => holds(current.draft, field)))
          return refuse("conflict");
        for (const field of intent.set)
          if (field.field === "status") {
            const status = stateOf(field.value, task.area);
            if ((status === "running" || status === "needs_you") && status !== task.status)
              return refuse("set_by_zephium");
          }
        let draft = intent.set.reduce(write, current.draft);
        const next = draft.content as TaskContent;
        // A new home with no state named moves a task between the Inbox and Ready.
        if (!intent.set.some((field) => field.field === "status")) {
          if (next.area === null && next.status !== "inbox")
            draft = write(draft, { field: "status", value: "inbox" });
          else if (next.area !== null && next.status === "inbox")
            draft = write(draft, { field: "status", value: "ready" });
        }
        const placed = draft.content as TaskContent;
        if (placed.area === null && placed.status !== "inbox") return refuse("needs_area");
        if (placed.area !== null && placed.status === "inbox") return refuse("invalid");
        if (placed.project && projects.get(placed.project)?.area !== placed.area)
          return refuse("invalid");
        return applied({ ...current, revision: bump(current.revision), draft });
      }
      case "complete_task": {
        const current = records.get(intent.id);
        const task = current && taskOf(current);
        if (!current || !task) return refuse("not_found");
        if (
          current.trashed ||
          (intent.expect_revision && intent.expect_revision !== current.revision)
        )
          return refuse("conflict");
        return applied({
          ...current,
          revision: bump(current.revision),
          draft: { ...current.draft, content: finish(task, "done") },
        });
      }
      case "trash":
      case "restore":
      case "replace": {
        const current = records.get(intent.id);
        if (!current) return refuse("not_found");
        if (current.revision !== intent.expected_revision) return refuse("conflict");
        return applied({
          ...current,
          revision: bump(current.revision),
          draft:
            intent.kind === "replace" ? adoptDraft(structuredClone(intent.draft)) : current.draft,
          trashed:
            intent.kind === "trash" ? true : intent.kind === "restore" ? false : current.trashed,
        });
      }
      case "create_project":
      case "update_project":
      case "trash_project":
      case "restore_project": {
        let project: Project;
        if (intent.kind === "create_project")
          project = {
            ...structuredClone(intent.draft),
            id: fresh(),
            revision: "1",
            trashed: false,
            created_at: "100",
            updated_at: "100",
          };
        else {
          const current = projects.get(intent.id);
          if (!current) return refuse("not_found");
          if (current.revision !== intent.expected_revision) return refuse("conflict");
          project = { ...current, revision: bump(current.revision) };
          if (intent.kind === "update_project")
            for (const field of intent.set)
              if (field.field === "dates")
                project = { ...project, start: field.start, target: field.target };
              else if (field.field === "position")
                project = { ...project, sort_key: field.sort_key };
              else if (field.field === "area") project = { ...project, area: field.area };
              else project = { ...project, [field.field]: field.value };
          else project = { ...project, trashed: intent.kind === "trash_project" };
          // A trashed project's tasks stay in its area, loose.
          if (intent.kind === "trash_project")
            for (const record of tasks()) {
              const task = taskOf(record)!;
              if (task.project === project.id)
                records.set(record.id, {
                  ...record,
                  revision: bump(record.revision),
                  draft: { ...record.draft, content: { ...task, project: null } },
                });
            }
        }
        projects.set(project.id, project);
        return { kind: "project_applied", request_id: request, project: structuredClone(project) };
      }
      default:
        return refuse("unavailable");
    }
  }

  function answer(call: ResourceCall): ResourceResponse {
    switch (call.kind) {
      case "acknowledge":
        return { kind: "acknowledged" };
      case "get": {
        const record = records.get(call.id);
        return record
          ? { kind: "record", record: structuredClone(record) }
          : { kind: "error", error: "not_found" };
      }
      case "get_task": {
        const record = records.get(call.id);
        const task = record && taskOf(record);
        if (!record || !task || record.trashed) return { kind: "error", error: "not_found" };
        return {
          kind: "task_detail",
          detail: {
            row: row(record),
            description: task.description,
            steps: task.details.steps ?? [],
            related: [],
            links: [],
            github: [],
            desks: [],
            sessions: [],
            reminders: task.reminders,
            repeat: task.repeat,
            context: task.context ?? null,
            activity: { entries: [], before: null },
          },
        };
      }
      case "task_activity":
        return records.has(call.task)
          ? { kind: "task_activity", page: { entries: [], before: null } }
          : { kind: "error", error: "not_found" };
      case "list_tasks":
        return page(call.query);
      case "task_overview":
        return { kind: "task_overview", projects: summaries(), counts: counts(call.today) };
      case "list":
        return {
          kind: "page",
          items: [...records.values()]
            .filter(
              (record) =>
                record.draft.content.kind === call.query.kind &&
                record.trashed === call.query.trashed &&
                record.draft.title.toLowerCase().includes(call.query.search.toLowerCase()) &&
                (call.query.completed == null ||
                  taskOf(record)?.completed === call.query.completed),
            )
            .map(summary),
          next: null,
        };
      case "mutate":
        return mutate(call.command.request_id, call.command.intent);
    }
  }

  async function call(
    expected: string,
    request: ResourceCall_Deserialize,
  ): Promise<FrameResourceReply_Serialize> {
    const sent = request as unknown as ResourceCall;
    const reply = (response: ResourceResponse, owner: string | null = profile) =>
      ({ profile: owner, response }) as unknown as FrameResourceReply_Serialize;
    if (expected !== profile) return reply({ kind: "error", error: "unavailable" }, null);
    if (sent.kind !== "mutate") return reply(answer(sent));
    const cached = receipts.get(sent.command.request_id);
    if (cached) return reply(structuredClone(cached.response));
    const response = answer(sent);
    if (response.kind !== "error") receipts.set(sent.command.request_id, { profile, response });
    return reply(response);
  }

  /** The reply as the frame reads it, for tests that look at shapes directly. */
  const read = async (expected: string, request: ResourceCall) =>
    (await call(
      expected,
      request as unknown as ResourceCall_Deserialize,
    )) as unknown as ResourceReply;

  return { records, projects, call, read };
}
