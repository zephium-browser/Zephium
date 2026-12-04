import type {
  AutomationCall,
  AutomationDraft,
  AutomationRefusal,
  AutomationReply_Serialize as AutomationReply,
  AutomationResult,
  AutomationRun_Serialize as AutomationRun,
  Automation_Serialize as Automation,
  InboxCallV1,
  InboxItem_Serialize as InboxItem,
} from "$shared/ipc/bindings";

export const PROFILE = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
export const AREA = "01J9ZQ3V6Q4M8Y2K7T5R1N0AR1";
export const DESKS = [
  { id: "desk-launch", label: "Launch" },
  { id: "desk-pricing", label: "Pricing research" },
];

const hoursAgo = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();

function draft(over: Partial<AutomationDraft> = {}): AutomationDraft {
  return {
    name: "Weekly review",
    enabled: true,
    trigger: { version: "v1", trigger: { kind: "schedule", hour: 9, minute: 0, weekdays: [1] } },
    recipe: {
      version: "v1",
      instruction: "Every Monday, write up what I finished last week and what is due.",
      desk: "desk-launch",
    },
    location: "local",
    grants: [],
    ...over,
  };
}

function automation(id: string, over: Partial<AutomationDraft> = {}): Automation {
  return {
    id,
    area: AREA,
    owner: null,
    draft: draft(over),
    output: `${id}-out`,
    revision: 1,
    created_at: hoursAgo(72),
    updated_at: hoursAgo(72),
  };
}

function run(automation: string, id: string, over: Partial<AutomationRun> = {}): AutomationRun {
  return {
    id,
    automation,
    started_at: hoursAgo(2),
    finished_at: hoursAgo(1.9),
    status: "done",
    summary: { kind: "no_change" },
    result_version: 1,
    diff: null,
    error: null,
    ...over,
  };
}

/** The look's automations: one of each state the list draws. */
export function scene() {
  const stripe = automation("a-stripe", {
    name: "Stripe pricing",
    trigger: {
      version: "v1",
      trigger: {
        kind: "page_change",
        url: "https://stripe.com/pricing",
        selector: null,
        threshold: 0,
      },
    },
    recipe: {
      version: "v1",
      instruction: "Watch stripe.com/pricing and tell me what changed.",
      desk: "desk-pricing",
    },
  });
  const week = automation("a-week");
  const issues = automation("a-issues", {
    name: "New Zephium issues",
    trigger: {
      version: "v1",
      trigger: { kind: "schedule", hour: 8, minute: 30, weekdays: [1, 2, 3, 4, 5] },
    },
    recipe: { version: "v1", instruction: "Summarise new issues in Zephium.", desk: "desk-launch" },
  });
  const rivals = automation("a-rivals", {
    name: "Competitor news",
    enabled: false,
    trigger: { version: "v1", trigger: { kind: "schedule", hour: 17, minute: 0, weekdays: [5] } },
  });
  return {
    items: [stripe, week, issues, rivals],
    runs: new Map<string, AutomationRun[]>([
      [
        "a-stripe",
        [
          run("a-stripe", "r3", {
            summary: { kind: "output", excerpt: "Pro plan now $25 per seat" },
            diff: { removed: "Pro $20 per seat / month", added: "Pro $25 per seat / month" },
            result_version: 3,
          }),
          run("a-stripe", "r2", { started_at: hoursAgo(26), finished_at: hoursAgo(26) }),
          run("a-stripe", "r1", {
            started_at: hoursAgo(50),
            finished_at: hoursAgo(50),
            summary: { kind: "baseline_established" },
          }),
        ],
      ],
      [
        "a-week",
        [
          run("a-week", "w1", {
            status: "waiting_on_you",
            finished_at: null,
            summary: { kind: "pending" },
          }),
        ],
      ],
      [
        "a-issues",
        [
          run("a-issues", "i1", {
            status: "running",
            finished_at: null,
            summary: { kind: "pending" },
          }),
        ],
      ],
      ["a-rivals", []],
    ]),
    results: new Map<string, AutomationResult>([
      [
        "a-stripe",
        {
          object: "a-stripe-out",
          version: 3,
          text: "Starter — free up to 1,000 events\nPro — $25 per seat / month\nScale — talk to sales",
        },
      ],
    ]),
  };
}

/** A native that keeps automations in memory and answers as Rust does. */
export function fakeNative(
  seed: ReturnType<typeof scene> & { next?: Map<string, string> } = scene(),
) {
  const items = [...seed.items];
  const runs = seed.runs;
  const results = seed.results;
  const calls: AutomationCall[] = [];
  let refuse: AutomationReply | null = null;
  let serial = 0;
  const call = async (call: AutomationCall): Promise<AutomationReply> => {
    calls.push(call);
    if (refuse && call.kind !== "list" && call.kind !== "runs" && call.kind !== "result") {
      const reply = refuse;
      refuse = null;
      return reply;
    }
    switch (call.kind) {
      case "list":
        return {
          kind: "list",
          items: [...items],
          next: null,
          times: items.map((one) => {
            const last = runs.get(one.id)?.[0];
            return {
              automation: one.id,
              last_run: last ? { ...last, diff: null } : null,
              next_run: seed.next?.get(one.id) ?? null,
            };
          }),
        };
      case "runs":
        return { kind: "runs", items: runs.get(call.id) ?? [], next: null };
      case "result":
        return { kind: "result", value: results.get(call.id) ?? null };
      case "create": {
        const made = { ...automation(`a-new-${++serial}`), draft: call.draft };
        items.push(made);
        return { kind: "saved", automation: made };
      }
      case "update":
      case "set_enabled": {
        const at = items.findIndex((one) => one.id === call.id);
        if (at === -1) return { kind: "error", error: "not_found" };
        if (items[at]!.revision !== call.revision) return { kind: "error", error: "conflict" };
        const next = {
          ...items[at]!,
          revision: call.revision + 1,
          draft:
            call.kind === "update" ? call.draft : { ...items[at]!.draft, enabled: call.enabled },
        };
        items[at] = next;
        return { kind: "saved", automation: next };
      }
      case "delete": {
        const at = items.findIndex((one) => one.id === call.id);
        if (at === -1) return { kind: "error", error: "not_found" };
        items.splice(at, 1);
        return { kind: "deleted" };
      }
      case "run_now":
        return {
          kind: "run",
          run: run(call.id, `now-${++serial}`, { status: "queued", summary: { kind: "pending" } }),
        };
    }
  };
  return {
    call,
    calls,
    items,
    refuseNext(reply: AutomationReply) {
      refuse = reply;
    },
  };
}

/** An Inbox whose decisions include one automation run waiting on the person. */
export function needsInbox(automation: string | null) {
  const item: InboxItem | null = automation
    ? {
        id: { durable: "inbox-1" },
        generation: "g1",
        reason: { kind: "automation_run", automation, run: "w1" },
        kind: "needs_you",
        source: { kind: "system" },
        area: AREA,
        area_name: null,
        task: null,
        task_title: null,
        title: "Send the weekly review?",
        detail: "",
        untrusted: false,
        danger: false,
        options: [],
        recommendation: null,
        group: null,
        created_at: hoursAgo(1),
        expires_at: null,
      }
    : null;
  return async (call: InboxCallV1) => {
    if (call.kind === "page")
      return {
        kind: "page",
        sections: item ? [{ kind: "needs_you", groups: [{ key: null, members: [item] }] }] : [],
        counts: { needs_you: item ? 1 : 0, results: 0, updates: 0, captures: 0 },
        next: null,
      };
    return { kind: "error", error: { kind: "invalid" } };
  };
}

/**
 * Native's `automation_draft`, reading the words as plainly as a test needs: a page to watch,
 * or a time on some weekdays. It proposes the area's first desk, off, as Rust does.
 */
export function fakeDraft() {
  let refuse: AutomationRefusal | null = null;
  const texts: string[] = [];
  const days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
  const answer = async (text: string, _area: string) => {
    texts.push(text);
    if (refuse) {
      const error = refuse;
      refuse = null;
      return { status: "error" as const, error };
    }
    const lower = text.toLowerCase();
    const url = /https:\/\/[^\s,;)]+/u.exec(text)?.[0];
    const at = /\bat (\d{1,2})\b/u.exec(lower);
    const trigger: AutomationDraft["trigger"]["trigger"] = url
      ? { kind: "page_change", url, selector: null, threshold: 0 }
      : {
          kind: "schedule",
          hour: at ? Number(at[1]) : /\bmorning\b/u.test(lower) ? 8 : 9,
          minute: 0,
          weekdays: /\bweekdays?\b/u.test(lower)
            ? [1, 2, 3, 4, 5]
            : days.flatMap((day, index) => (lower.includes(day) ? [index + 1] : [])),
        };
    const name = text
      .split(/[.,;:]/u)[0]!
      .trim()
      .split(/\s+/u)
      .slice(0, 6)
      .join(" ");
    return {
      status: "ok" as const,
      data: {
        name,
        enabled: false,
        trigger: { version: "v1" as const, trigger },
        recipe: { version: "v1" as const, instruction: text, desk: DESKS[0]!.id },
        location: "local" as const,
        grants: [],
      } satisfies AutomationDraft,
    };
  };
  return {
    answer,
    texts,
    refuseNext(refusal: AutomationRefusal) {
      refuse = refusal;
    },
  };
}
