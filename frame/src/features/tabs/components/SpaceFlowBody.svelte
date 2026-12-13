<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import LazyView from "$shared/ui/LazyView";
  import type { SpaceFlow } from "../lib/space-flow.svelte";
  import { loadEditor, loadSwitcher } from "./space-views";

  let { flow }: { flow: SpaceFlow } = $props();
  const labels = $derived({
    loadingLabel: m.panel_loading(),
    failureLabel: m.panel_load_failed(),
    retryLabel: m.panel_retry(),
  });

  // Listen from the moment the panel opens, including while its list loads.
  let ctrl = $state(false);
  $effect(() => {
    if (!flow.open) return;
    const read = (event: KeyboardEvent) => (ctrl = event.ctrlKey);
    const clear = () => (ctrl = false);
    window.addEventListener("keydown", read, true);
    window.addEventListener("keyup", read, true);
    window.addEventListener("blur", clear);
    return () => {
      window.removeEventListener("keydown", read, true);
      window.removeEventListener("keyup", read, true);
      window.removeEventListener("blur", clear);
      clear();
    };
  });
</script>

{#if flow.editing !== null}
  {@const editing = flow.editing}
  {#key editing.id}
    <LazyView loader={loadEditor} {...labels}>
      {#snippet children(SpaceEditor)}
        <SpaceEditor
          space={editing}
          fresh={flow.fresh}
          deletable={flow.spaces.length > 1}
          onclose={(done) => flow.finished(done)}
        />
      {/snippet}
    </LazyView>
  {/key}
{:else}
  <LazyView loader={loadSwitcher} {...labels}>
    {#snippet children(SpaceSwitcher)}
      <SpaceSwitcher
        spaces={flow.spaces}
        active={flow.active?.id ?? null}
        open={flow.open}
        {ctrl}
        making={flow.making !== null}
        failed={flow.makeFailed}
        onchoose={(id) => flow.choose(id)}
        onedit={(space, rename) => flow.edit(space.id, rename)}
        onnew={() => void flow.make()}
        focus={flow.listFocus}
        onfocused={() => flow.tookFocus()}
      />
    {/snippet}
  </LazyView>
{/if}
