import type {
  FrameResourceReply_Serialize,
  ResourceCall_Deserialize,
  ResourceCommand_Deserialize,
  ResourceDraft_Deserialize,
  ResourceIntent_Deserialize,
} from "./bindings";

export type ResourceResponse = FrameResourceReply_Serialize["response"];
export type ResourceReply = { profile: string | null; response: ResourceResponse };
export type ResourceDraft = ResourceDraft_Deserialize;
export type ResourceIntent = ResourceIntent_Deserialize;
export type ResourceCommand = ResourceCommand_Deserialize;
export type ResourceCall = ResourceCall_Deserialize;
