<script lang="ts">
  import { PlusSignIcon } from "../lib/icons";
  import BarTool from "../components/bar/BarTool.svelte";
  let open = $state(false);
</script>

<div class="stage" data-island>
  <BarTool icon={PlusSignIcon} label="Attach" wide {open} onopenchange={(next) => (open = next)}>
    {#snippet content()}<label>Search tabs <input type="search" /></label>
      <p>Titles and addresses of the tabs in this window, not their contents</p>{/snippet}
  </BarTool>
</div>

<style>
  .stage {
    display: flex;
    align-items: flex-end;
    block-size: 400px;
    padding: 40px;
  }
</style>
