import type {
  BatchPlan,
  GroupKey,
  InboxErrorV1 as InboxError,
  InboxId,
  InboxKind,
  OptionLabel,
  PairPreset,
  TaskPriority,
} from "$shared/ipc/bindings";
import type { ResourceError } from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";
import type { InboxItem, InboxOption } from "./model";
import { clockWords, dayWords } from "./days";

type Named = Exclude<OptionLabel, { text: string }>;

const OPTION: Record<Named, () => string> = {
  allow: m.inbox_option_allow,
  allow_always: m.inbox_option_allow_always,
  deny: m.inbox_option_deny,
  confirm: m.inbox_option_confirm,
  accept: m.inbox_option_accept,
  resume: m.inbox_option_resume,
  start_fresh: m.inbox_option_start_fresh,
  take_back: m.inbox_option_take_back,
  trust_and_start: m.inbox_option_trust_and_start,
  open_settings: m.inbox_option_open_settings,
  make_task: m.inbox_option_make_task,
  link_task: m.inbox_option_link_task,
  dismiss: m.inbox_option_dismiss,
  done: m.inbox_option_done,
  cancel: m.inbox_option_cancel,
  ready: m.inbox_option_ready,
  schedule: m.inbox_option_schedule,
  reply: m.inbox_option_reply,
  make_tasks: m.inbox_option_make_tasks,
  review_on_github: m.inbox_option_review_on_github,
  merge: m.inbox_option_merge,
  later: m.inbox_option_later,
};

/** A typed label in the person's language; an agent's own words as it wrote them. */
export const optionLabel = (label: OptionLabel): string =>
  typeof label === "object" ? label.text : (OPTION[label]?.() ?? m.inbox_more());

const PAIR_ALLOW: Record<PairPreset, () => string> = {
  command_line: m.inbox_control_allow,
  read: m.inbox_control_allow_read,
  read_and_change: m.inbox_control_allow_read_and_change,
};

const PAIR_CAN: Record<PairPreset, () => string> = {
  command_line: m.inbox_control_can_command_line,
  read: m.inbox_control_can_read,
  read_and_change: m.inbox_control_can_read_and_change,
};

const pairPreset = (option: InboxOption): PairPreset | null =>
  option.effect.kind === "control_pair" && option.effect.answer.kind === "allow"
    ? option.effect.answer.preset
    : null;

/** What an answer's button says; a pairing preset in plain words. */
export const answerLabel = (option: InboxOption): string => {
  const preset = pairPreset(option);
  return preset ? PAIR_ALLOW[preset]() : optionLabel(option.label);
};

export type ControlAsk = {
  question: string;
  can: string;
  allow: InboxOption;
  deny: InboxOption | null;
  others: InboxOption[];
};

/** A tool asking to connect, as one plain question: who, what it may do, allow or deny. */
export function controlAsk(item: InboxItem): ControlAsk | null {
  const allows = item.options.filter((option) => pairPreset(option) !== null);
  const allow = allows[0];
  if (!allow) return null;
  const preset = pairPreset(allow)!;
  const deny =
    item.options.find(
      (option) => option.effect.kind === "control_pair" && option.effect.answer.kind === "deny",
    ) ?? null;
  return {
    question:
      allows.length === 1 && preset === "command_line"
        ? m.inbox_control_ask_cli()
        : m.inbox_control_ask({ client: item.title }),
    can: PAIR_CAN[preset](),
    allow,
    deny,
    others: allows.slice(1),
  };
}

/** "Allow all once", "Accept all": what one answer to a whole group says. */
export const allLabel = (option: InboxOption) =>
  option.label === "allow"
    ? m.inbox_allow_all()
    : m.inbox_all({ label: optionLabel(option.label) });

export const SECTION: Record<InboxKind, () => string> = {
  needs_you: m.inbox_needs_you,
  result: m.inbox_results,
  update: m.inbox_updates,
  capture: m.inbox_captures,
};

/** Who an item is from, in a word. */
export function sourceName(item: InboxItem): string {
  const source = item.source;
  if (source.kind === "agent") return source.provider.label;
  if (source.kind === "control") return source.client;
  if (source.kind === "github") return source.repo;
  if (source.kind === "you") return m.inbox_source_you();
  if (item.reason?.kind === "automation_run") return m.inbox_source_automation();
  return m.inbox_source_system();
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["minute", 60],
  ["hour", 24],
  ["day", 7],
  ["week", 4.35],
  ["month", 12],
  ["year", Infinity],
];

/** "4 min ago" as the language says it; under a minute is "now". */
export function ago(at: number, now: number): string {
  const format = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "short" });
  let value = Math.max(0, now - at) / 60_000;
  if (value < 1) return format.format(0, "second");
  for (const [unit, next] of UNITS) {
    if (value < next) return format.format(-Math.floor(value), unit);
    value /= next;
  }
  return "";
}

/** "Codex · Fix the onboarding crash": who it is from and what it is about. */
export function sourceLine(item: InboxItem): string {
  const author = item.source.kind === "github" ? item.source.author : null;
  return [
    sourceName(item),
    author,
    item.task_title && item.task_title !== item.title ? item.task_title : item.area_name,
  ]
    .filter((part): part is string => !!part)
    .join(" · ");
}

const PRIORITY: Record<TaskPriority, (() => string) | null> = {
  none: null,
  low: m.task_priority_low,
  medium: m.task_priority_medium,
  high: m.task_priority_high,
  urgent: m.task_priority_urgent,
};

export type CaptureFacts = {
  due_date: string | null;
  due_time: string | null;
  deadline: string | null;
  priority: TaskPriority;
};

/** "Tomorrow 9:30 · High": what a capture was read as; null when it said neither. */
export function captureLine(facts: CaptureFacts | null, today: string): string | null {
  if (!facts) return null;
  const words = {
    today: m.task_due_today(),
    tomorrow: m.task_due_tomorrow(),
    yesterday: m.task_due_yesterday(),
  };
  const day = facts.due_date ?? facts.deadline;
  const date = day
    ? [
        dayWords(day, today, words),
        facts.due_date && facts.due_time ? clockWords(facts.due_time) : null,
      ]
        .filter(Boolean)
        .join(" ")
    : null;
  const parts = [date, PRIORITY[facts.priority]?.() ?? null].filter(
    (part): part is string => !!part,
  );
  return parts.length ? parts.join(" · ") : null;
}

export function groupTitle(group: GroupKey, members: readonly InboxItem[]): string {
  const count = members.length;
  const first = members[0];
  if (group.kind === "session")
    return m.inbox_group_session({ agent: first ? sourceName(first) : "", count });
  if (group.kind === "client") return m.inbox_group_client({ client: group.client, count });
  if (group.kind === "github")
    return group.author
      ? m.inbox_group_github({ count, author: group.author, repo: group.repo })
      : m.inbox_group_repo({ count, repo: group.repo });
  return m.inbox_group_provider({ agent: first ? sourceName(first) : "", count });
}

export function recommendationLine(item: InboxItem, option: InboxOption): string {
  const label = optionLabel(option.label);
  const reason = item.recommendation?.reason.trim();
  return reason
    ? m.inbox_recommended_why({ option: label, reason })
    : m.inbox_recommended({ option: label });
}

/** Why an answer did not go through, without technical words. */
export function refusalText(error: InboxError | ResourceError): string {
  const kind = typeof error === "string" ? error : error.kind;
  if (kind === "invalid" || kind === "stale" || kind === "conflict")
    return m.inbox_refused_invalid();
  if (kind === "private") return m.inbox_private();
  if (kind === "needs_area") return m.inbox_needs_area();
  return m.inbox_refused();
}

/** What a held answer is doing while it can still be taken back. */
export function heldText(option: InboxOption): string {
  switch (option.effect.kind) {
    case "task_done":
      return m.inbox_held_done();
    case "task_cancel":
      return m.inbox_held_cancel();
    case "task_ready":
      return m.inbox_held_ready();
    case "task_take_back":
      return m.inbox_held_take_back();
    case "accept_result":
      return m.inbox_held_accept();
    case "schedule":
      return m.inbox_held_schedule();
    default:
      return m.inbox_held_dismiss();
  }
}

const quoted = (item: InboxItem | undefined) => (item ? `“${item.title}”` : "");

/** "Allow 5 · Leave 1: “Sponsor mail” · Answer separately: “Merge share links”". */
export function planSummary(plan: BatchPlan, find: (id: InboxId) => InboxItem | undefined): string {
  const counts = new Map<string, number>();
  for (const [id, option] of plan.apply) {
    const chosen = find(id)?.options.find((one) => one.id === option);
    const label = chosen ? optionLabel(chosen.label) : option;
    counts.set(label, (counts.get(label) ?? 0) + 1);
  }
  const parts = [...counts].map(([label, count]) => m.inbox_plan_apply({ label, count }));
  if (plan.leave.length)
    parts.push(
      m.inbox_plan_leave({
        count: plan.leave.length,
        names: plan.leave.map((id) => quoted(find(id))).join(", "),
      }),
    );
  if (plan.separately.length)
    parts.push(
      m.inbox_plan_separately({
        names: plan.separately.map(([id]) => quoted(find(id))).join(", "),
      }),
    );
  return parts.length ? parts.join(" · ") : m.inbox_plan_nothing();
}
