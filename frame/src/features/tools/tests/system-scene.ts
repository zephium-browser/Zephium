import type {
  AreaV1_Serialize,
  InboxItem_Serialize as InboxItem,
  InboxOption,
  Project_Serialize as Project,
} from "$shared/ipc/bindings";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";

/** A real-looking week of one person's work: two projects, a life, agents at work. */
const AREAS = { zephium: "area-zephium", terax: "area-terax", life: "area-life" } as const;

const pad = (n: number) => String(n).padStart(2, "0");
function dayFrom(offset: number) {
  const at = new Date();
  at.setDate(at.getDate() + offset);
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

function area(id: string, name: string, open: number, today: number): AreaV1_Serialize {
  return {
    space: { id, name, icon: null, color: 0, theme: null, tabs: 0, previews: [] },
    settings: {
      space: id,
      revision: "1",
      rules: {
        text: "",
        start_on_ready: false,
        agent_mode: "ask",
        review_finished: false,
        allow: [],
      },
      connections: { repos: [], folders: [] },
      default_agent: null,
    },
    counts: { needs_you: 0, today, open },
  } as AreaV1_Serialize;
}

export const areas = () => [
  area(AREAS.zephium, "Zephium", 9, 3),
  area(AREAS.terax, "Terax", 4, 1),
  area(AREAS.life, "Personal", 3, 1),
];

function project(id: string, areaId: string, title: string, target: string | null): Project {
  return {
    id,
    revision: "1",
    trashed: false,
    created_at: "100",
    updated_at: "100",
    area: areaId,
    title,
    goal: "",
    state: "active",
    start: null,
    target,
    sort_key: null,
  } as Project;
}

export function seedTasks(server: ReturnType<typeof resourceTestServer>) {
  const launch = "proj-launch";
  const docs = "proj-docs";
  server.projects.set(launch, project(launch, AREAS.zephium, "1.1 launch", dayFrom(9)));
  server.projects.set(docs, project(docs, AREAS.terax, "Docs site", null));
  const t = (id: string, title: string, shape: Parameters<typeof taskRecord>[2]) =>
    server.records.set(id, taskRecord(id, title, shape));
  t("t01", "Reply to Vercel about the open-source sponsorship", { area: null });
  t("t02", "Look at how Raycast does extension reviews", { area: null });
  t("t03", "Book a dentist appointment", { area: null });
  t("t04", "Renew the Coolify server certificate", {
    area: AREAS.zephium,
    due_date: dayFrom(-1),
    details: { priority: "high" },
  });
  t("t05", "Review CodeRabbit comments on the tab switcher PR", {
    area: AREAS.zephium,
    project: launch,
    due_date: dayFrom(0),
    details: {
      priority: "urgent",
      steps: [
        { id: "s1", title: "Outside-diff comments", completed: true },
        { id: "s2", title: "Focus ring nits", completed: false },
        { id: "s3", title: "Reply on the thread", completed: false },
      ],
    },
  });
  t("t06", "Record the Remotion intro for the 1.1 video", {
    area: AREAS.zephium,
    project: launch,
    due_date: dayFrom(0),
    due_time: "14:00",
  });
  t("t07", "Answer the zsh prompt issue in Terax", {
    area: AREAS.terax,
    due_date: dayFrom(0),
  });
  t("t08", "Run 5 km", {
    area: AREAS.life,
    due_date: dayFrom(0),
    due_time: "07:30",
    repeat: { every: 1, unit: "day", from: "schedule", weekdays: [] },
  } as never);
  t("t09", "Write the 1.1 release notes", {
    area: AREAS.zephium,
    project: launch,
    due_date: dayFrom(2),
  });
  t("t10", "Ship Terax 0.9", {
    area: AREAS.terax,
    due_date: dayFrom(4),
    details: { deadline: dayFrom(5), priority: "high" },
  });
  t("t11", "Call Mum", { area: AREAS.life, due_date: dayFrom(5) });
  t("t12", "Move the docs search to Pagefind", { area: AREAS.terax, project: docs });
  t("t13", "Draft the Zephium Cloud pricing page", { area: AREAS.zephium, project: launch });
  t("t14", "Triage new Terax issues", {
    area: AREAS.terax,
    status: "running",
    owner: "agent",
  });
  t("t15", "Clean up stale branches in zephium", {
    area: AREAS.zephium,
    status: "needs_you",
    owner: "agent",
  });
  t("t16", "Order the new keyboard switches", { area: AREAS.life });
  t("t17", "Fix the Windows custom-protocol queue", {
    area: AREAS.zephium,
    status: "done",
    details: { completed_at: String(Math.floor(Date.now() / 1000) - 3600) },
  });
}

const opt = (
  id: string,
  label: InboxOption["label"],
  klass: InboxOption["class"],
  tone: InboxOption["tone"] = "neutral",
  effect: InboxOption["effect"] = { kind: "dismiss" },
): InboxOption => ({ id, label, tone, class: klass, once: true, effect });

const minutesAgo = (minutes: number) => String(Date.now() - minutes * 60_000);

function item(id: string, extra: Partial<InboxItem>): InboxItem {
  return {
    id: { live: id },
    generation: "1",
    reason: null,
    kind: "needs_you",
    source: { kind: "system" },
    area: null,
    area_name: null,
    task: null,
    task_title: null,
    title: "",
    detail: "",
    untrusted: true,
    danger: false,
    options: [],
    recommendation: null,
    group: null,
    created_at: minutesAgo(5),
    expires_at: null,
    ...extra,
  } as InboxItem;
}

const agentAnswer = (session: string, native: string) =>
  ({ kind: "agent_answer", session, request: "r", native }) as const;

export const waiting = (): InboxItem[] => [
  item("codex-run", {
    source: {
      kind: "agent",
      session: "codex-1",
      provider: { kind: "codex", label: "Codex", acp_agent: null },
    },
    area: AREAS.zephium,
    area_name: "Zephium",
    task: "t05",
    task_title: "Review CodeRabbit comments on the tab switcher PR",
    title: "Run pnpm --dir frame run check?",
    detail: "pnpm --dir frame run check",
    options: [
      opt("allow", "allow", "affirm", "primary", agentAnswer("codex-1", "allow")),
      opt("always", "allow_always", "affirm", "neutral", agentAnswer("codex-1", "always")),
      opt("deny", "deny", "negate", "neutral", agentAnswer("codex-1", "deny")),
    ],
    created_at: minutesAgo(2),
  }),
  item("claude-q", {
    source: {
      kind: "agent",
      session: "claude-1",
      provider: { kind: "claude", label: "Claude Code", acp_agent: null },
    },
    area: AREAS.terax,
    area_name: "Terax",
    title: "Which branch should the docs fix go on?",
    detail: "main has the new sidebar; release/0.9 is what users run today.",
    options: [
      opt("main", { text: "main" }, "neutral", "neutral", agentAnswer("claude-1", "main")),
      opt(
        "release",
        { text: "release/0.9" },
        "neutral",
        "neutral",
        agentAnswer("claude-1", "release"),
      ),
      opt("reply", "reply", "neutral", "neutral", { kind: "reply", session: "claude-1" }),
    ],
    created_at: minutesAgo(14),
  }),
  item("auto-review", {
    reason: { kind: "automation_run", automation: "a-stripe", run: "r3" },
    area: AREAS.zephium,
    area_name: "Zephium",
    title: "Stripe pricing changed: Pro is now $25 per seat",
    detail: "Pro $20 per seat / month → Pro $25 per seat / month",
    untrusted: true,
    options: [
      opt("accept", "accept", "affirm", "primary", { kind: "accept_result" }),
      opt("task", "make_task", "neutral", "neutral", { kind: "make_task_from_update" }),
      opt("dismiss", "dismiss", "negate"),
    ],
    created_at: minutesAgo(95),
  }),
  item("result-week", {
    kind: "result",
    reason: { kind: "automation_run", automation: "a-week", run: "w0" },
    title: "Weekly review written",
    detail: "12 tasks finished, 4 due this week.",
    options: [opt("dismiss", "dismiss", "negate")],
    created_at: minutesAgo(300),
  }),
];

export const sectionsOf = (items: InboxItem[]) =>
  (["needs_you", "result", "update", "capture"] as const)
    .map((kind) => ({
      kind,
      groups: items
        .filter((one) => one.kind === kind)
        .map((one) => ({ key: null, members: [one] })),
    }))
    .filter((section) => section.groups.length);

export const countsOf = (items: InboxItem[]) => ({
  needs_you: items.filter((one) => one.kind === "needs_you").length,
  results: items.filter((one) => one.kind === "result").length,
  updates: 0,
  captures: items.filter((one) => one.kind === "capture").length,
});

/** A small stand-in for Rust's capture grammar: a day word, #area and !priority. */
export function readCapture(text: string, today: string) {
  const spans: { start_utf16: number; end_utf16: number; kind: string }[] = [];
  let title = text;
  let date: string | null = null;
  let area: string | null = null;
  let priority = "none";
  const take = (pattern: RegExp, kind: string, apply: (match: string) => void) => {
    const found = pattern.exec(text);
    if (!found) return;
    spans.push({ start_utf16: found.index, end_utf16: found.index + found[0].length, kind });
    title = title.replace(found[0], "");
    apply(found[0]);
  };
  take(/\btomorrow\b/u, "date", () => (date = dayFrom(1)));
  take(/#\w+/u, "area", (match) => {
    const named = areas().find(
      (one) => one.space.name.toLowerCase() === match.slice(1).toLowerCase(),
    );
    area = named?.space.id ?? null;
  });
  take(/!(high|urgent|low|medium)\b/u, "priority", (match) => (priority = match.slice(1)));
  void today;
  return {
    status: "ok" as const,
    data: {
      title: title.replace(/\s+/gu, " ").trim(),
      notes: "",
      area,
      project: null,
      owner: "you",
      agent: null,
      priority,
      date,
      time: null,
      repeat: null,
      spans: spans.sort((a, b) => a.start_utf16 - b.start_utf16),
      ambiguities: [],
      area_name: null,
      project_name: null,
    },
  };
}
