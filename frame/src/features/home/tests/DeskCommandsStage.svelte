<script lang="ts">
  import type { HomeModel, ThreadView } from "$domain/home";
  import HomeSearchGroups from "../components/HomeSearchGroups.svelte";

  let {
    home,
    threads,
    onstep,
    onoverview,
  }: {
    home: HomeModel;
    threads: readonly ThreadView[];
    onstep: (step: -1 | 1) => void;
    onoverview: (overview: boolean) => void;
  } = $props();
</script>

{#snippet none()}{/snippet}

<div class="stage">
  <HomeSearchGroups
    stage={{
      home,
      placements: null,
      open: [],
      map: null,
      lead: null,
      centre: null,
      marked: null,
      onopen: () => {},
      onintent: () => {},
      mark: () => null,
      saved: () => null,
      threads,
      current: threads.at(-1)?.id ?? null,
      overview: false,
      fit: 0,
      onoverview,
      onstep,
      ledger: async () => null,
    }}
    onfield={() => {}}
    focus={() => {}}
    top={0}
    bottom={0}
    children={none}
  />
</div>

<style>
  .stage {
    position: relative;
    inline-size: 800px;
    block-size: 600px;
  }
</style>
