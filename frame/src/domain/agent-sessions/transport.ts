import type {
  AgentAnswerV1,
  AgentConfigureV1,
  AgentContinueV1,
  AgentDiscoverPageV1,
  AgentDiscoverV1,
  AgentFolderV1,
  AgentFoundV1,
  AgentHandoffChipV1,
  AgentItemV1,
  AgentItemsPageV1,
  AgentLinksChanged,
  AgentLinkV1,
  AgentNeedsChanged,
  AgentProviderLabelV1,
  AgentProviderV1,
  AgentRefusalV1,
  AgentSendInputV1,
  AgentSendV1,
  AgentSessionIdV1,
  AgentSessionsChanged,
  AgentStartV1,
  AgentStreamV1,
  AgentTilesChanged,
  AttachmentV1,
  Capabilities,
  HandoffRef,
} from "$shared/ipc/bindings";

export type AgentScope = { profile: string; space: string };
export type AgentDeskAreas = (
  scope: AgentScope,
  desk: string,
) => readonly { area: string; task: string | null }[];
export type AgentResultRef = { session: string; source?: HandoffRef["source"] };

export interface AgentTransport {
  subscribe(
    scope: AgentScope,
    receive: {
      sessions: (event: AgentSessionsChanged) => void;
      tiles: (event: AgentTilesChanged) => void;
      needs: (event: AgentNeedsChanged) => void;
      links?: (event: AgentLinksChanged) => void;
    },
  ): () => void;
  providers(refresh: boolean): Promise<AgentProviderV1[]>;
  launchOptions(provider: AgentProviderLabelV1): Promise<Capabilities>;
  defaultFolder(space: string, task: string | null): Promise<AgentFolderV1 | null>;
  pickFolder(): Promise<AgentFolderV1 | null>;
  trustFolder(grant: string): Promise<void>;
  start(input: AgentStartV1): Promise<AgentSessionIdV1>;
  discover(input: AgentDiscoverV1): Promise<AgentDiscoverPageV1>;
  preview(found: AgentFoundV1): Promise<AgentItemV1[]>;
  continue(input: AgentContinueV1): Promise<AgentSessionIdV1>;
  copy(session: string): Promise<AgentSessionIdV1>;
  focus(session: string | null, receive: (event: AgentStreamV1) => void): Promise<AgentItemsPageV1>;
  items(session: string, before: string, limit: number): Promise<AgentItemsPageV1>;
  send(input: AgentSendInputV1): Promise<AgentSendV1>;
  interrupt(session: string): Promise<void>;
  stop(session: string): Promise<void>;
  restart(session: string): Promise<void>;
  restartInFolder(session: string, grant: string): Promise<void>;
  answer(session: string, request: string, answer: AgentAnswerV1): Promise<void>;
  configure(input: AgentConfigureV1): Promise<void>;
  browserAccess(session: string, on: boolean): Promise<void>;
  rename(session: string, title: string): Promise<void>;
  resolveHandoff(target: string, from: AgentResultRef): Promise<AgentHandoffChipV1>;
  attach(kind: AttachmentV1["kind"], tab: string | null): Promise<AttachmentV1 | null>;
  recover(session: string, action: "sign_in" | "update"): Promise<void>;
  place(session: string, desk: string): Promise<void>;
  leave(session: string): Promise<void>;
  links(desk: string): Promise<AgentLinkV1[]>;
  link(desk: string, from: string, to: string): Promise<AgentLinkV1>;
  linkBack(link: string, back: boolean, limit: number | null): Promise<AgentLinkV1>;
  unlink(link: string): Promise<void>;
}

export type AgentOutcome<T> =
  { kind: "settled"; value: T } | { kind: "refused"; reason: AgentRefusalV1 };

const refusals: readonly AgentRefusalV1[] = [
  "private",
  "not_found",
  "folder",
  "create_folder",
  "admission_timeout",
  "folder_timeout",
  "needs_trust",
  "full",
  "provider",
  "full_access_confirmation_required",
  "page_attachment_unsupported",
  "invalid",
  "busy",
  "unavailable",
];

export async function agentOutcome<T>(invoke: () => Promise<T>): Promise<AgentOutcome<T>> {
  try {
    return { kind: "settled", value: await invoke() };
  } catch (reason) {
    return {
      kind: "refused",
      reason: refusals.find((refusal) => refusal === reason) ?? "unavailable",
    };
  }
}
