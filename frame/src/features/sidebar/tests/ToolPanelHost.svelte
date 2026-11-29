<script lang="ts">
  import ToolPanel from "../components/ToolPanel.svelte";

  let {
    overPage = false,
    menuOpen = false,
    fieldTakesEscape = false,
  }: { overPage?: boolean; menuOpen?: boolean; fieldTakesEscape?: boolean } = $props();

  function own(event: KeyboardEvent) {
    if (!fieldTakesEscape || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as HTMLElement).blur();
  }
  let column = $state<HTMLElement>();
</script>

<div class="column" bind:this={column}>
  <button type="button" class="opener">Open</button>
</div>
<button type="button" class="behind">Behind</button>
<ToolPanel anchor={column} columnWidth={240} {overPage}>
  {#snippet children(kind)}<div>
      <input aria-label={`${kind} field`} data-tool-focus onkeydown={own} />
      {#if menuOpen}<div data-open="true"></div>{/if}
    </div>{/snippet}
</ToolPanel>

<style>
  .column {
    position: fixed;
    inset-block: 0;
    inset-inline-start: 0;
    inline-size: 240px;
  }

  .behind {
    position: fixed;
    inset-block-start: 40px;
    inset-inline-start: 1000px;
  }
</style>
