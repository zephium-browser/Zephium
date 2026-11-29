import type {
  FrameResourceReply_Serialize,
  ResourceCall_Deserialize,
  ResourceCommand_Deserialize,
  ResourceContent_Deserialize,
  ResourceDraft_Deserialize,
  ResourceIntent_Deserialize,
} from "./bindings";

/*
 * Specta renders the generic `ResourceResponse<S>` and the deserialize form of
 * `ResourceContent` (whose task variant carries a serde alias) as externally
 * wrapped variants, `{ applied: { kind: "applied", … } }`. Both enums are
 * internally tagged in Rust (`#[serde(tag = "kind")]`), so the wire carries
 * `{ kind: "applied", … }`. These aliases unwrap the generated variants and
 * add nothing of their own; they go once the generator renders the enums as
 * serde sends them.
 */
type Unwrap<U> = U extends unknown ? Extract<NonNullable<U[keyof U]>, { kind: string }> : never;

export type ResourceResponse = Unwrap<FrameResourceReply_Serialize["response"]>;
export type ResourceReply = { profile: string | null; response: ResourceResponse };

type ResourceContent = Unwrap<ResourceContent_Deserialize>;
export type ResourceDraft = Omit<ResourceDraft_Deserialize, "content"> & {
  content: ResourceContent;
};

type WithDrafts<I> = I extends { draft: ResourceDraft_Deserialize }
  ? Omit<I, "draft"> & { draft: ResourceDraft }
  : I extends { drafts: ResourceDraft_Deserialize[] }
    ? Omit<I, "drafts"> & { drafts: ResourceDraft[] }
    : I;

export type ResourceIntent = WithDrafts<ResourceIntent_Deserialize>;
export type ResourceCommand = Omit<ResourceCommand_Deserialize, "intent"> & {
  intent: ResourceIntent;
};
export type ResourceCall =
  | Exclude<ResourceCall_Deserialize, { kind: "mutate" }>
  | { kind: "mutate"; command: ResourceCommand };
