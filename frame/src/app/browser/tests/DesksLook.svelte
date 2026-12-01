<script lang="ts">
  import "$styles/global.css";
  import { loadNewTabSearch } from "$features/search";
  import { DeskToast, loadDesksOverview, loadMovePicker, loadSuggestChip } from "$features/desks";
  import LazyView from "$shared/ui/LazyView";

  let { scene }: { scene: "overview" | "picker" | "suggest" } = $props();
  const rows = ["Lisbon in March", "standing desk under 400", "Kitchen", "Taxes 2026"];
  let stage = $state<HTMLElement>();
  const cards = [
    { title: "flights to lisbon march", hosts: ["TAP Air Portugal", "Skyscanner"], x: 120, y: 180 },
    { title: "alfama apartments", hosts: ["Airbnb", "Booking.com"], x: 420, y: 180 },
  ];
</script>

<!-- The composition Shell draws: a stand-in left side beside the main view. -->
<div class="shell">
  <aside class="browser-sidebar">
    {#each rows as row (row)}<p>{row}</p>{/each}
  </aside>
  <div class="stage" bind:this={stage}>
    {#if scene === "suggest"}
      <div class="field">
        <LazyView loader={loadNewTabSearch} loadingLabel="" failureLabel="failed" retryLabel="retry"
          >{#snippet children(Search)}<Search
              tabId="tab"
              loadMenu={() => import("$shared/ui/Menu")}
            >
              {#snippet below()}<LazyView
                  loader={loadSuggestChip}
                  loadingLabel=""
                  failureLabel="failed"
                  retryLabel="retry">{#snippet children(Chip)}<Chip />{/snippet}</LazyView
                >{/snippet}
            </Search>{/snippet}</LazyView
        >
      </div>
    {:else if scene === "picker"}
      {#each cards as card (card.title)}
        <div
          class="card"
          style:inset-inline-start={`${card.x}px`}
          style:inset-block-start={`${card.y}px`}
        >
          <div class="frames">
            {#each card.hosts as host (host)}<span>{host}</span>{/each}
          </div>
          <strong>{card.title}</strong>
        </div>
      {/each}
      <LazyView loader={loadMovePicker} loadingLabel="" failureLabel="failed" retryLabel="retry"
        >{#snippet children(Picker)}<Picker />{/snippet}</LazyView
      >
    {/if}
    <DeskToast floating />
  </div>
</div>
{#if scene === "overview" && stage}<LazyView
    loader={loadDesksOverview}
    loadingLabel=""
    failureLabel="failed"
    retryLabel="retry"
    >{#snippet children(Overview)}<Overview
        bounds={stage!.getBoundingClientRect()}
        onclose={() => {}}
      />{/snippet}</LazyView
  >{/if}

<style>
  .shell {
    display: flex;
    block-size: 100vh;
    background: var(--color-window, var(--color-canvas));
  }

  aside {
    inline-size: 220px;
    padding: 52px 10px;
  }

  aside p {
    margin: 0;
    padding: 7px 10px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .stage {
    position: relative;
    flex: 1;
    margin: 8px 8px 8px 0;
    overflow: hidden;
    border-radius: var(--radius-card);
    background-color: var(--color-canvas);
    background-image: radial-gradient(var(--ground-dot) 1px, transparent 1.2px);
    background-size: 22px 22px;
  }

  .field {
    position: absolute;
    inset-block-start: 96px;
    inset-inline: 0;
    display: flex;
    justify-content: center;
  }

  .field > :global(*) {
    inline-size: 560px;
    block-size: 50px;
  }

  .card {
    position: absolute;
    display: grid;
    gap: 10px;
    inline-size: 260px;
    padding: 12px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow:
      0 0 0 1px var(--color-border),
      var(--shadow-card);
    font-size: var(--text-body);
  }

  .frames {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    block-size: 120px;
  }

  .frames span {
    display: grid;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
    place-items: center;
  }
</style>
