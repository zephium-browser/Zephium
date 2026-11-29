import AgentNode from "./AgentNode.svelte";
import AgentFoldedNode from "./AgentFoldedNode.svelte";
import AskNode from "./AskNode.svelte";
import MadeNode from "./MadeNode.svelte";
import PartNode from "./PartNode.svelte";
import ReplyNode from "./ReplyNode.svelte";
import VisitNode from "./VisitNode.svelte";
import WayNode from "./WayNode.svelte";

/** The agent's nodes, fetched the first time a request to it is on the desk. */
export const agentNodes = {
  agent: AgentNode,
  agentFolded: AgentFoldedNode,
  ask: AskNode,
  made: MadeNode,
  part: PartNode,
  reply: ReplyNode,
  visit: VisitNode,
  way: WayNode,
};
