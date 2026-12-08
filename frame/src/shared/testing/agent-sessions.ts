import type {
  AgentFolderV1,
  AgentFoundV1,
  AgentItemV1,
  AgentNeedV1,
  AgentProviderV1,
  AgentSessionV1,
  Capabilities,
  ItemBody,
} from "$shared/ipc/bindings";

export const agentScope = { profile: "profile-one", space: "space-one" };
export const agentDesk = "desk-one";

export const codexProvider: AgentProviderV1 = {
  provider: { kind: "codex", label: "Codex", acp_agent: null },
  path: "/tools/codex",
  version: "1.0.0",
  signed_in: { kind: "yes", value: null },
  below_floor: false,
};

export const claudeProvider: AgentProviderV1 = {
  ...codexProvider,
  provider: { kind: "claude", label: "Claude Code", acp_agent: null },
  path: "/tools/claude",
};

export const agentCapabilities: Capabilities = {
  steer: true,
  fork: true,
  images: true,
  plan_mode: false,
  resume_after_restart: true,
  modes: [
    { id: "ask", label: "Ask" },
    { id: "danger-full-access", label: "Full access" },
  ],
  models: [{ id: "test-model", label: "Test model" }],
  efforts: ["low", "high"],
};

export const agentFolder: AgentFolderV1 = {
  grant: "folder-grant",
  display: "/projects/preview",
  trusted: false,
  settings_files: [".codex/config.toml", "AGENTS.md"],
};

export const agentSession: AgentSessionV1 = {
  session: "session-one",
  task: "area-one",
  request: "Review the original parser",
  started_at: "2026-11-28T11:00:00Z",
  tail: [{ id: "item-one", kind: "message", text: "Check the parser", at: "2026-11-28T12:00:00Z" }],
  provider: codexProvider.provider,
  title: "Review the parser",
  folder_name: "preview",
  model_label: "Test model",
  state: { kind: "ready", value: { awake: true } },
  line: "Read parser.ts",
  last_text: "Check the parser",
  requests: 0,
  plan: null,
  changed_files: 1,
  attention: true,
  attention_reason: "finished",
  origin: "new",
  pair_role: null,
  updated_at: "2026-11-28T12:00:00Z",
  folder_display: agentFolder.display,
  program_version: codexProvider.version,
  mode: "ask",
  effort: null,
  capabilities: agentCapabilities,
  browser_access: false,
  failure: null,
};

export const reviewerSession: AgentSessionV1 = {
  ...agentSession,
  session: "session-two",
  title: "Check the change",
  provider: claudeProvider.provider,
  capabilities: { ...agentCapabilities, steer: false },
};

export const agentFound: AgentFoundV1 = {
  provider: codexProvider.provider,
  native: "native-one",
  title: "Repair the parser",
  folder_display: agentFolder.display,
  branch: "fix/parser",
  updated_at: agentSession.updated_at,
  running_elsewhere: false,
  folder_exists: true,
};

export const agentNeed: AgentNeedV1 = {
  session: agentSession.session,
  task: agentSession.task,
  request: "request-one",
  kind: {
    kind: "command",
    command: "pnpm test parser",
    cwd: agentFolder.display,
    reason: "Check the focused parser regression.",
  },
  summary: "Run parser tests",
  options: [
    { native: "cancel", label: "Cancel", kind: "cancel" },
    {
      native: "acceptWithExecpolicyAmendment",
      label: "Always allow this command",
      kind: "allow_always",
    },
    { native: "accept", label: "Allow once", kind: "allow_once" },
  ],
  created_at: agentSession.updated_at,
};

export function agentItem(seq: number, body: ItemBody, rev = 1): AgentItemV1 {
  return { id: `item-${seq}`, seq: String(seq), turn: "turn-one", rev, status: "done", body };
}

export const agentItems = (
  [
    { kind: "user", text: "Check the parser", attachments: [], handoff: null },
    { kind: "reasoning", summary: "Read the existing parser and its tests." },
    {
      kind: "command",
      command: "pnpm test parser",
      cwd: agentFolder.display,
      output_tail: Array.from({ length: 14 }, (_, index) => `Output ${index + 1}`).join("\n"),
      exit_code: 0,
      duration_ms: 810,
    },
    {
      kind: "file_change",
      files: [
        {
          path: "src/parser.ts",
          kind: { kind: "update" },
          diff: "@@ -1 +1 @@\n-return null;\n+return value;",
          added: 1,
          removed: 1,
        },
      ],
    },
    {
      kind: "tool",
      server: "workspace",
      name: "read_file",
      input: '{"path":"parser.ts"}',
      result: "File read",
      error: false,
    },
    { kind: "search", query: "parser regression" },
    { kind: "plan", entries: [{ text: "Run the focused tests", status: "completed" }] },
    { kind: "subagent", label: "Review tests", parent: "item-6" },
    { kind: "notice", level: "info", text: "The focused tests passed." },
    {
      kind: "agent",
      markdown:
        "**Verified.** [Read more](https://example.com/parser) [unsafe](javascript:alert(1)) <img src=x>",
    },
  ] satisfies ItemBody[]
).map((body, index) => agentItem(index, body));
