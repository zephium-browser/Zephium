import { mockBindings } from "$shared/testing/bindings";
import { accountFixture } from "$shared/testing/account";
import { snapshot as homeSnapshot } from "$shared/testing/home-wire";
import { models } from "$shared/testing/work-models";
import type { commands, WorkEnvironmentEdit, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";

export function mockDeskBindings(overrides: Partial<typeof commands> = {}) {
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    searchShortcutDefaults: async () => [],
    settingGet: async () => null,
    faviconProbe: async () => true,
    blockerStats: async () => ({
      status: "ok",
      data: { today: 0, last7Days: 0, days: [0, 0, 0, 0, 0, 0, 0] },
    }),
    timeCall: async () => ({ kind: "focus_days", days: [] }),
    homeSnapshot: async () => homeSnapshot([]),
    deskCall: async () => ({ kind: "listed", desks: [], next: null, selected: null, held: 0 }),
    deskAgentCall: async () => ({ kind: "refused", refusal: "model" }),
    accountGet: async () => ({
      account: accountFixture({ hosted_models: false }),
      fault: null,
      retry_after: null,
    }),
    // A person with a model set up: the agent asks for one before it starts.
    workModels: async (profile) => ({
      ...models({ lead: "anthropic/claude-opus-5-5", keys: { anthropic: "valid" } }),
      profile,
    }),
    workModelsReady: async (profile) => ({
      version: 1,
      profile,
      ready: true,
      missing_roles: [],
      fault: null,
    }),
    ...overrides,
  });
}

export function mockDeskEnvironment(
  initial: WorkEnvironmentSnapshot,
  edit?: (intent: WorkEnvironmentEdit) => Partial<WorkEnvironmentSnapshot>,
): typeof commands.workCall {
  let snapshot = initial;
  let draft = { profile: initial.profile, space: initial.space, revision: "1", text: "" };
  const next = (revision: string) => String(BigInt(revision) + 1n);
  return async (profile, call) => {
    const unavailable = {
      version: 1,
      profile,
      reply: { kind: "error", error: "not_found" },
    } as const;
    if (profile !== snapshot.profile || call.kind !== "environment") return unavailable;
    const { request } = call;
    switch (request.kind) {
      case "read_selected":
        if (request.id !== snapshot.id) return unavailable;
        return {
          version: 1,
          profile,
          reply: { kind: "environment", reply: { kind: "snapshot", snapshot } },
        };
      case "composer_read":
      case "composer_save": {
        if (request.space !== snapshot.space) return unavailable;
        if (request.kind === "composer_save") {
          if (request.expected !== draft.revision)
            return { version: 1, profile, reply: { kind: "error", error: "conflict" } };
          draft = { ...draft, revision: next(draft.revision), text: request.text };
        }
        return {
          version: 1,
          profile,
          reply: { kind: "environment", reply: { kind: "composer", draft } },
        };
      }
      case "command": {
        if (request.intent.kind !== "edit" || request.intent.id !== snapshot.id || !edit)
          return unavailable;
        snapshot = { ...snapshot, ...edit(request.intent.edit), revision: next(snapshot.revision) };
        return {
          version: 1,
          profile,
          reply: {
            kind: "environment",
            reply: {
              kind: "applied",
              command: request.command,
              applied_revision: snapshot.revision,
              applied_view_revision: snapshot.view.revision,
              replayed: false,
              snapshot,
            },
          },
        };
      }
      case "checkpoint": {
        snapshot = { ...snapshot, view: { ...request.view, revision: next(request.expected) } };
        return {
          version: 1,
          profile,
          reply: {
            kind: "environment",
            reply: {
              kind: "checkpointed",
              expected: request.expected,
              applied_view_revision: snapshot.view.revision,
              replayed: false,
              snapshot,
            },
          },
        };
      }
      default:
        return unavailable;
    }
  };
}
