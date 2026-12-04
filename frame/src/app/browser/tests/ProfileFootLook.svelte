<script lang="ts">
  import "$styles/global.css";
  import { ProfileMenu } from "$features/dock";
</script>

<!-- The foot of the toolbar, with the room beside it the menu opens into. -->
<div class="stage">
  <div class="browser-sidebar column">
    <div class="rest"></div>
    <ProfileMenu />
  </div>
</div>

<style>
  .stage {
    display: flex;
    padding: 16px;
    padding-inline-end: 300px;
    background: var(--color-canvas);
  }

  .column {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 48px;
    height: 560px;
    padding-block-end: 8px;
    background: var(--color-chrome);
  }

  .rest {
    flex: 1;
  }
</style>
