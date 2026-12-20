<script lang="ts">
  import "$styles/global.css";
  import AccountButton from "../components/AccountButton.svelte";
</script>

<!-- The top bar's right end: profile trigger, then the window caption reserve. -->
<div class="topbar">
  <div class="spacer"></div>
  <div class="account-slot"><AccountButton name="Ada Lovelace" direction="down" /></div>
  <div class="caption"></div>
</div>

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: 8px;
    box-sizing: border-box;
    inline-size: 100vw;
    block-size: 44px;
    padding-inline: 8px;
    background: var(--color-chrome);
  }

  .spacer {
    flex: 1;
  }

  .account-slot {
    display: flex;
    flex: none;
  }

  .caption {
    flex: none;
    inline-size: 138px;
  }
</style>
