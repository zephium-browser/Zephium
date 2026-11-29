<script lang="ts" module>
  import type { Component } from "svelte";
  import type { HomeNode } from "../../lib/layout";

  type Drawn = Record<string, Component<{ id: string; data: { item: HomeNode } }>>;
  let drawn = $state.raw<Drawn | null>(null);
  let asked: Promise<void> | null = null;
  const load = () =>
    (asked ??= import("./map-nodes").then(
      (module) => {
        drawn = module.mapNodes as unknown as Drawn;
      },
      () => {
        asked = null;
      },
    ));
</script>

<script lang="ts">
  import { getContext } from "svelte";
  import { homeTop, type HomeTop } from "../../lib/context";

  let { id, data }: { id: string; data: { item: HomeNode } } = $props();
  const top = getContext<HomeTop>(homeTop);
  if (!drawn) void load();
  const Node = $derived(drawn?.[data.item.kind]);
</script>

<!-- A map or its folded chip, drawn once their kinds and the desk's map host are in. -->
{#if Node && top.map}<Node {id} {data} />{/if}
