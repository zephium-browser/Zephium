<script lang="ts">
  import { frameMoment } from "$shared/canvas";
  import type { IconRef } from "$shared/ipc/bindings";
  import type { MapSearch } from "$domain/home";
  import HomeSearchGroup from "../components/HomeSearchGroup.svelte";
  import MapLayer from "../components/map/MapLayer.svelte";
  import type { HomeTop } from "../lib/context";
  import type { HomeNode } from "../lib/layout";
  import type { MapHost } from "../lib/map/host.svelte";

  /** A map on a desk as a window shows it: the left side, the field, the island and the camera at rest. */
  let {
    host,
    search,
    icon,
    side = 248,
  }: {
    host: MapHost;
    search: MapSearch;
    icon: (ref: IconRef | null) => ImageData | null;
    side?: number;
  } = $props();
  const TOP = 64;
  const FOOT = 64;
  let width = $state(window.innerWidth);
  let height = $state(window.innerHeight);
  const desk = $derived({ x: side, y: 8, width: width - side - 8, height: height - 16 });
  const { laid } = $derived(host.lay(search));
  const view = $derived(
    frameMoment(laid.content, null, {
      width: desk.width,
      height: desk.height,
      top: TOP,
      bottom: FOOT,
    }),
  );
  const nodes = $derived<HomeNode[]>([
    {
      kind: "map",
      id: `m:${search.id}`,
      box: { x: 0, y: 0, width: laid.width, height: laid.height },
      search,
      laid,
    } as HomeNode,
  ]);
  const top: HomeTop = {
    intent: () => {},
    activate: () => {},
    fold: () => {},
    select: () => {},
    selected: () => false,
    hover: () => {},
    lit: () => false,
    arrived: () => false,
    icon: (ref) => icon(ref),
    mark: () => null,
    saved: () => null,
    elements: null,
    measure: () => {},
    get map() {
      return host;
    },
    ledger: async () => null,
    well: null,
  };
  let stage = $state<HTMLElement>();
  const bounds = $derived(
    new DOMRect(desk.x, desk.y + TOP + 20, desk.width, desk.height - TOP - 20),
  );
</script>

<svelte:window bind:innerWidth={width} bind:innerHeight={height} />

<div class="stage" bind:this={stage}>
  <aside class="side browser-sidebar" style:inline-size={`${side}px`}>
    <span class="lights" aria-hidden="true"><i></i><i></i><i></i></span>
  </aside>
  <main
    class="desk"
    style:left={`${desk.x}px`}
    style:top={`${desk.y}px`}
    style:width={`${desk.width}px`}
    style:height={`${desk.height}px`}
  >
    <div
      class="plane"
      style:transform={`translate(${view.x}px, ${view.y}px) scale(${view.zoom})`}
      data-zoom={view.zoom}
    >
      <HomeSearchGroup {nodes} box={nodes[0]!.box} head={undefined} {top} />
    </div>
    <div class="field" aria-hidden="true"><span>Search or enter an address</span></div>
    <div class="island" data-desk-foot aria-hidden="true"></div>
  </main>
  <MapLayer {host} layer={stage ?? null} {bounds} behind={null} {icon} />
</div>

<style>
  .stage {
    position: fixed;
    inset: 0;
    background: var(--color-canvas);
  }

  .side {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
  }

  .lights {
    display: flex;
    gap: 8px;
    padding: 18px 16px;
  }

  .lights i {
    inline-size: 12px;
    block-size: 12px;
    border-radius: 50%;
    background: var(--color-fill-strong);
  }

  .desk {
    position: absolute;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background: var(--color-canvas);
    box-shadow: var(--shadow-home-object);
  }

  .plane {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    transform-origin: 0 0;
  }

  .field {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 50%;
    display: flex;
    align-items: center;
    box-sizing: border-box;
    inline-size: 520px;
    block-size: 48px;
    margin-inline-start: -260px;
    padding-inline: 20px;
    border-end-start-radius: var(--radius-panel);
    border-end-end-radius: var(--radius-panel);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-faint);
    font-size: var(--text-body);
  }

  .island {
    position: absolute;
    inset-block-end: 12px;
    inset-inline-start: 50%;
    inline-size: 320px;
    block-size: 44px;
    margin-inline-start: -160px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }
</style>
