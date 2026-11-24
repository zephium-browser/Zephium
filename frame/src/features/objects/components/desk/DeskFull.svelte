<script module lang="ts">
  const loaders = {
    plot: () => import("../full/Plot.svelte"),
    sheet: () => import("../full/Sheet.svelte"),
    picks: () => import("../full/Picks.svelte"),
    plan: () => import("../full/Plan.svelte"),
    list: () => import("../full/List.svelte"),
    code: () => import("../full/Code.svelte"),
    document: () => import("../full/Document.svelte"),
  };
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type {
    DeskAgentMadeV1_Serialize as AgentMade,
    DeskAgentRequestV1_Serialize as AgentRequest,
  } from "$shared/ipc/bindings";
  import RenderMade from "../full/RenderMade.svelte";
  import { deskReply, deskView } from "../../lib/desk";

  let { request, made }: { request: AgentRequest; made: AgentMade | null } = $props();
  let view = $derived(
    made ? deskView(made) : request.reply ? deskReply(`${request.id}/reply`, request.reply) : null,
  );
</script>

<!-- A thing the agent made, at reading size. -->
<div class="full">
  {#if view}<RenderMade object={view} {loaders} centre />{:else}<p class="unread">
      {m.agent_made_unreadable()}
    </p>{/if}
</div>

<style>
  .full {
    box-sizing: border-box;
    inline-size: min(100%, 880px);
    margin-inline: auto;
    padding: 24px 28px 40px;
  }

  .unread {
    margin: 48px 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-align: center;
  }
</style>
