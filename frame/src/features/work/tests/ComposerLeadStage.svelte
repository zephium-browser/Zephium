<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { DeskComposer } from "$domain/work-environment";
  import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";

  let props: Omit<ComponentProps<typeof WorkEnvironmentWorkspace>, "oncomposer"> = $props();
  let composer = $state.raw<DeskComposer | null>(null);
</script>

<!-- The desk's field draws the composer's lead, its +, before the switch. -->
<div class="field">{@render composer?.lead?.()}</div>
<WorkEnvironmentWorkspace {...props} oncomposer={(next) => (composer = next)} />
