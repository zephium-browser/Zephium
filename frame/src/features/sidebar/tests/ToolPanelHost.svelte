<script lang="ts">
  import ToolPanel from "../components/ToolPanel.svelte";

  let {
    overPage = false,
    menuOpen = false,
    fieldTakesEscape = false,
    headed = 0,
  }: {
    overPage?: boolean;
    menuOpen?: boolean;
    fieldTakesEscape?: boolean;
    /** Height of the sidebar's own row above the tool, as the lights' row is. */
    headed?: number;
  } = $props();

  function own(event: KeyboardEvent) {
    if (!fieldTakesEscape || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as HTMLElement).blur();
  }
</script>

<aside
  class="browser-sidebar column"
  style:padding-block-start={headed ? `${headed}px` : undefined}
>
  <div class="toolbar">
    <button type="button" class="opener" data-tool="history">Open</button>
  </div>
  <ToolPanel {overPage}>
    {#snippet children(kind)}<div>
        <input aria-label={`${kind} field`} data-tool-focus onkeydown={own} />
        {#if menuOpen}<div data-open="true"></div>{/if}
      </div>{/snippet}
  </ToolPanel>
</aside>
<button type="button" class="behind">Behind</button>

<style>
  .column {
    position: fixed;
    inset-block: 0;
    inset-inline-start: 0;
    display: flex;
    inline-size: 448px;
  }

  .toolbar {
    flex: none;
    inline-size: 48px;
  }

  .behind {
    position: fixed;
    inset-block-start: 40px;
    inset-inline-start: 1000px;
  }
</style>
