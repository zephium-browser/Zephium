import {
  ArrowUpRight01Icon,
  Calendar03Icon,
  Delete02Icon,
  Flag02Icon,
  Folder01Icon,
  PlayIcon,
  StopIcon,
  UserIcon,
} from "@hugeicons/core-free-icons";
import type { MenuEntry } from "$shared/ui/Menu";
import * as m from "$shared/i18n/messages";
import type {
  AreaV1_Serialize as Area,
  ProjectSummary_Serialize as ProjectSummary,
  TaskAgent,
  TaskOwner_Serialize as TaskOwner,
  TaskPriority,
  TaskRow_Serialize as TaskRow,
  TaskState_Serialize as TaskState,
} from "$shared/ipc/bindings";
import { addDays, nextWeek } from "./calendar";
import { priorities } from "./entries";
import { PRIORITY_LABEL, STATE_LABEL, PERSON_STATES } from "./labels";
import { PRIORITY_ICON } from "./priority";

/** The agents a task can be handed to by name. Others come from the area's default. */
export const AGENTS: { provider: TaskAgent["provider"]; label: string }[] = [
  { provider: "codex", label: "Codex" },
  { provider: "claude", label: "Claude Code" },
];

/** What a picker entry asks for, read back from its id. */
export type Choice =
  | { kind: "open" }
  | { kind: "state"; state: TaskState }
  | { kind: "priority"; priority: TaskPriority }
  | { kind: "day"; date: string | null }
  | { kind: "pick-day" }
  | { kind: "home"; area: string | null; project: string | null }
  | { kind: "owner"; owner: TaskOwner; agent: TaskAgent["provider"] | null }
  | { kind: "delete" }
  | { kind: "restore" }
  | { kind: "start" }
  | { kind: "stop" };

export function readChoice(id: string): Choice | null {
  const [kind, a = "", b = ""] = id.split(":");
  switch (kind) {
    case "open":
    case "delete":
    case "restore":
    case "start":
    case "stop":
    case "pick-day":
      return { kind } as Choice;
    case "state":
      return PERSON_STATES.includes(a as TaskState) ? { kind, state: a as TaskState } : null;
    case "priority":
      return (priorities as readonly string[]).includes(a)
        ? { kind, priority: a as TaskPriority }
        : null;
    case "day":
      return { kind, date: a === "none" ? null : a };
    case "home":
      return { kind, area: a || null, project: b || null };
    case "owner":
      if (a === "you") return { kind, owner: "you", agent: null };
      if ((a === "agent" || a === "both") && AGENTS.some((one) => one.provider === b))
        return { kind, owner: a, agent: b as TaskAgent["provider"] };
      return null;
  }
  return null;
}

export function stateEntries(current: TaskState): MenuEntry[] {
  const agents: TaskState[] = ["running", "needs_you"];
  return [
    ...PERSON_STATES.map((state) => ({
      kind: "item" as const,
      id: `state:${state}`,
      label: STATE_LABEL[state](),
      checked: current === state,
    })),
    { kind: "separator" as const },
    ...agents.map((state) => ({
      kind: "item" as const,
      id: `agent-state:${state}`,
      label: STATE_LABEL[state](),
      hint: m.tasks_agents_set_this(),
      checked: current === state,
      disabled: true,
    })),
  ];
}

export const priorityEntries = (current: TaskPriority): MenuEntry[] =>
  [...priorities].reverse().map((priority) => ({
    kind: "item",
    id: `priority:${priority}`,
    label: PRIORITY_LABEL[priority](),
    icon: PRIORITY_ICON[priority],
    checked: current === priority,
  }));

export function dayEntries(today: string, current: string | null): MenuEntry[] {
  return [
    { kind: "item", id: `day:${today}`, label: m.task_due_today(), checked: current === today },
    {
      kind: "item",
      id: `day:${addDays(today, 1)}`,
      label: m.task_due_tomorrow(),
      checked: current === addDays(today, 1),
    },
    { kind: "item", id: `day:${nextWeek(today)}`, label: m.task_due_next_week() },
    { kind: "item", id: "pick-day", label: m.task_due_schedule(), icon: Calendar03Icon },
    ...(current ? [{ kind: "item" as const, id: "day:none", label: m.task_due_clear() }] : []),
  ];
}

/** Areas, each with its active projects, and the Inbox for a task with no home yet. */
export function homeEntries(
  areas: readonly Area[],
  projects: readonly ProjectSummary[],
  current: { area: string | null; project: string | null },
  inbox = true,
): MenuEntry[] {
  const entries: MenuEntry[] = inbox
    ? [
        {
          kind: "item",
          id: "home::",
          label: m.tasks_no_area(),
          checked: current.area === null,
        },
        { kind: "separator" },
      ]
    : [];
  for (const area of areas) {
    const inside = projects.filter(
      (one) =>
        one.project.area === area.space.id && !one.project.trashed && one.project.state !== "done",
    );
    const itself: MenuEntry = {
      kind: "item",
      id: `home:${area.space.id}:`,
      label: inside.length ? m.tasks_area_all({ area: area.space.name }) : area.space.name,
      checked: current.area === area.space.id && current.project === null,
    };
    if (!inside.length) entries.push(itself);
    else
      entries.push({
        kind: "submenu",
        label: area.space.name,
        entries: [
          itself,
          { kind: "separator" },
          ...inside.map((one) => ({
            kind: "item" as const,
            id: `home:${area.space.id}:${one.project.id}`,
            label: one.project.title,
            checked: current.project === one.project.id,
          })),
        ],
      });
  }
  return entries;
}

export function ownerEntries(current: TaskOwner, agent: string | null): MenuEntry[] {
  return [
    { kind: "item", id: "owner:you", label: m.tasks_owner_you(), checked: current === "you" },
    ...AGENTS.map((one) => ({
      kind: "item" as const,
      id: `owner:agent:${one.provider}`,
      label: one.label,
      checked: current === "agent" && agent === one.provider,
    })),
    ...AGENTS.map((one) => ({
      kind: "item" as const,
      id: `owner:both:${one.provider}`,
      label: m.tasks_owner_both({ agent: one.label }),
      checked: current === "both" && agent === one.provider,
    })),
  ];
}

/** Everything a row's More menu and its context menu offer. */
export function rowEntries(
  row: TaskRow,
  context: {
    today: string;
    trashed: boolean;
    areas: readonly Area[];
    projects: readonly ProjectSummary[];
  },
): MenuEntry[] {
  if (context.trashed)
    return [{ kind: "item", id: "restore", label: m.task_restore(), icon: ArrowUpRight01Icon }];
  const agentOwned = row.owner !== "you";
  const working = row.status === "running" || row.status === "needs_you";
  return [
    { kind: "item", id: "open", label: m.tasks_open(), icon: ArrowUpRight01Icon },
    { kind: "separator" },
    {
      kind: "submenu",
      label: m.task_due_schedule(),
      icon: Calendar03Icon,
      entries: dayEntries(context.today, row.due_date),
    },
    {
      kind: "submenu",
      label: m.tasks_move(),
      icon: Folder01Icon,
      entries: homeEntries(
        context.areas,
        context.projects,
        { area: row.area, project: row.project?.id ?? null },
        row.project === null,
      ),
    },
    {
      kind: "submenu",
      label: m.tasks_owner(),
      icon: UserIcon,
      entries: ownerEntries(row.owner, row.agent?.kind ?? null),
    },
    {
      kind: "submenu",
      label: m.task_priority(),
      icon: Flag02Icon,
      entries: priorityEntries(row.priority),
    },
    ...(agentOwned
      ? [
          working
            ? { kind: "item" as const, id: "stop", label: m.tasks_agent_stop(), icon: StopIcon }
            : {
                kind: "item" as const,
                id: "start",
                label: m.tasks_agent_start({ agent: row.agent?.label ?? m.tasks_an_agent() }),
                icon: PlayIcon,
              },
        ]
      : []),
    { kind: "separator" },
    { kind: "item", id: "delete", label: m.task_delete(), icon: Delete02Icon, danger: true },
  ];
}
