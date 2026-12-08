<script lang="ts">
  import Island from "../components/bar/Island.svelte";
</script>

<div class="stage">
  <button type="button" class="elsewhere">Desk</button>
  <Island>
    {#snippet status()}<span class="line" style="grid-area: line">
        <button type="button">Follow up</button>
      </span>{/snippet}
    {#snippet tools()}<button type="button" aria-label="Add">+</button>{/snippet}
  </Island>
</div>

<style>
  .stage {
    display: grid;
    justify-items: center;
    gap: 40px;
    inline-size: 600px;
    padding: 40px;
  }
</style>
