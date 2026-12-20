<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { tabs } from "$domain/tabs";
  import { airspaceCut } from "$session/airspace.svelte";
  import Toast from "$shared/ui/Toast";
  import * as m from "$shared/i18n/messages";
  import { prism } from "../lib/prism.svelte";
  import QualityPicker from "./QualityPicker.svelte";

  /** Window-level Prism surfaces: the Quality Picker and the start notice.
   *  Both float above page views through their own airspace cuts and never
   *  block the page. */
  let { onopen }: { onopen: () => void } = $props();

  const NOTICE_MS = 4500;

  onMount(() => prism.init());
  // The list and its settings follow the active Space.
  $effect(() => {
    void tabs.activeSpaceId();
    void prism.load();
  });
  onDestroy(() => prism.dispose());

  let notice = $derived(prism.notice());

  type CutParams = Parameters<typeof airspaceCut>[1];
  /** The toast positions itself; its own box is what the cut must cover. */
  function toastCut(node: HTMLElement, params: CutParams) {
    const toast = node.querySelector<HTMLElement>(".ui-toast");
    return airspaceCut(toast ?? node, params);
  }
</script>

<QualityPicker />

{#if notice}{#key notice}
    <div
      class="prism-toast"
      data-airspace-key="prism-toast"
      use:toastCut={{ key: "prism-toast", active: notice !== null, radius: 14 }}
    >
      <Toast
        message={notice.message}
        tone={notice.tone}
        duration={notice.tone === "danger" ? 0 : NOTICE_MS}
        actionLabel={m.prism_open_downloads()}
        closeLabel={m.prism_close()}
        onaction={() => {
          prism.dismissNotice();
          onopen();
        }}
        onclose={() => prism.dismissNotice()}
      />
    </div>
  {/key}{/if}

<style>
  /* The toast places itself; this wrapper only carries its airspace cut. */
  .prism-toast {
    position: absolute;
    width: 0;
    height: 0;
  }
</style>
