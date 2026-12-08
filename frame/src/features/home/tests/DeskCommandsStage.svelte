<script lang="ts">
  import type { CanvasSearchGroup, DeskFlow } from "$shared/canvas";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import type { HomeModel, ThreadView } from "$domain/home";
  import HomeSearchGroups from "../components/HomeSearchGroups.svelte";

  let {
    home,
    threads,
    onflow,
    onoverview,
  }: {
    home: HomeModel;
    threads: readonly ThreadView[];
    onflow: (open: string | null) => void;
    onoverview: (overview: boolean) => void;
  } = $props();
  const seen = (flow: DeskFlow) => {
    onflow(flow.open);
    return "";
  };
</script>

{#snippet drawn(
  _groups: readonly CanvasSearchGroup[],
  _keyboard: CanvasKeyboard,
  _first: string | null,
  _open: boolean,
  flow: DeskFlow,
)}{seen(flow)}{/snippet}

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
      overview: false,
      fit: 0,
      onoverview,
      ledger: async () => null,
    }}
    work={{ boxes: [], runs: [], open: null }}
    onfield={() => {}}
    focus={() => {}}
    top={0}
    bottom={0}
    children={drawn}
  />
</div>

<style>
  .stage {
    position: relative;
    inline-size: 800px;
    block-size: 600px;
  }
</style>
