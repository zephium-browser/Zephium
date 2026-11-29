import type {
  InboxId,
  InboxItem_Serialize as InboxItem,
  InboxKind,
  InboxOption,
  InboxSection_Serialize as InboxSection,
} from "$shared/ipc/bindings";

export const option = (id: string, extra: Partial<InboxOption> = {}): InboxOption => ({
  id,
  label: "allow",
  tone: "neutral",
  class: "affirm",
  once: true,
  effect: { kind: "agent_answer", session: "s", request: "r", native: id },
  ...extra,
});

export const allow = option("allow");
export const deny = option("deny", {
  label: "deny",
  class: "negate",
  effect: { kind: "agent_answer", session: "s", request: "r", native: "deny" },
});
export const dismiss = option("dismiss", {
  label: "dismiss",
  class: "negate",
  effect: { kind: "dismiss" },
});

export function item(id: InboxId, extra: Partial<InboxItem> = {}): InboxItem {
  return {
    id,
    generation: "1",
    reason: null,
    kind: "needs_you",
    source: {
      kind: "agent",
      session: "s",
      provider: { kind: "codex", label: "Codex", acp_agent: null },
    },
    area: null,
    area_name: null,
    task: null,
    task_title: null,
    title: "Run the tests?",
    detail: "",
    untrusted: true,
    danger: false,
    options: [allow, deny],
    recommendation: null,
    group: null,
    created_at: "1",
    expires_at: null,
    ...extra,
  };
}

/** Rust's sections: each item alone unless it names a group, members together in order. */
export function sections(items: InboxItem[]): InboxSection[] {
  const order: InboxKind[] = ["needs_you", "result", "update", "capture"];
  return order
    .map((kind) => {
      const groups: InboxSection["groups"] = [];
      for (const one of items.filter((entry) => entry.kind === kind)) {
        const last = groups.at(-1);
        if (one.group && last?.key && JSON.stringify(last.key) === JSON.stringify(one.group))
          last.members.push(one);
        else groups.push({ key: one.group, members: [one] });
      }
      return { kind, groups };
    })
    .filter((section) => section.groups.length);
}
