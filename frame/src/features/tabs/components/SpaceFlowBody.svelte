<script lang="ts">
  import { loadAreaEditor, loadAreaSwitcher } from "$features/areas";
  import type { SpaceFlow } from "../lib/space-flow.svelte";
  import { spaceKeys } from "../lib/space-keys";

  let { flow }: { flow: SpaceFlow } = $props();
</script>

<!-- The contents load the first time they open. -->
{#if flow.editing !== null}
  {#key flow.editing.id}{#await loadAreaEditor() then { default: AreaEditor }}<AreaEditor
        space={flow.editing}
        fresh={flow.fresh}
        deletable={flow.spaces.length > 1}
        onclose={(done) => flow.finished(done)}
      />{/await}{/key}
{:else}
  {#await loadAreaSwitcher() then { default: AreaSwitcher }}<AreaSwitcher
      spaces={flow.spaces}
      active={flow.active?.id ?? null}
      open={flow.open}
      making={flow.making !== null}
      failed={flow.makeFailed}
      keysOf={spaceKeys}
      onchoose={(id) => flow.choose(id)}
      onedit={(space, rename) => flow.edit(space.id, rename)}
      onnew={() => void flow.make()}
    />{/await}
{/if}
