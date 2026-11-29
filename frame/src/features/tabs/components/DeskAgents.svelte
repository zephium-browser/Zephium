<script lang="ts">
  import { untrack } from "svelte";
  import { deskRuns } from "$domain/desk-runs";
  import DeskAgentList from "./DeskAgentList.svelte";

  let {
    profile,
    space,
    desk,
    onbring,
    onnew,
  }: {
    profile: string;
    space: string;
    desk: string;
    /** Puts the desk in front, so the canvas can show what was asked for. */
    onbring: () => void;
    onnew: () => void;
  } = $props();

  $effect(() => {
    const scope = { profile, space, desk };
    untrack(() => deskRuns.follow(scope));
  });
  $effect(() => {
    const refresh = () => deskRuns.refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      deskRuns.follow(null);
    };
  });
</script>

<DeskAgentList
  runs={deskRuns.rows}
  seed={desk}
  onopen={async (objective) => {
    if (await deskRuns.open(objective)) onbring();
  }}
  onnew={async () => {
    if (await deskRuns.release()) onnew();
  }}
/>
