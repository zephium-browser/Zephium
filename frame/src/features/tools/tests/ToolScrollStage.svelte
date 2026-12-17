<script lang="ts">
  import { untrack } from "svelte";
  import ToolFrame from "../components/ToolFrame.svelte";
  import LazyView from "$shared/ui/LazyView";
  import TallBody from "./TallBody.svelte";
  import { editTool, toolSession } from "$session/tool-drafts.svelte";

  let { profile }: { profile: string } = $props();
  const owner = untrack(() => profile);
  const session = toolSession(owner, "downloads");
  // The tool body is a separate chunk, so it mounts after the frame does.
  const load = () =>
    new Promise<{ default: typeof TallBody }>((resolve) =>
      setTimeout(() => resolve({ default: TallBody }), 20),
    );
</script>

<div style="height: 600px; display: flex">
  <ToolFrame
    tool="downloads"
    profile={owner}
    state={session}
    edit={(patch) => editTool(session, patch)}
    onclose={() => {}}
  >
    <LazyView loader={load} loadingLabel="Loading" failureLabel="Failed" retryLabel="Retry">
      {#snippet children(Body)}<Body />{/snippet}
    </LazyView>
  </ToolFrame>
</div>
