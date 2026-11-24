<script lang="ts" module>
  import type { Component } from "svelte";
  import type { HomeNode } from "../../lib/layout";

  type Drawn = Record<string, Component<{ id: string; data: { item: HomeNode } }>>;
  let drawn = $state.raw<Drawn | null>(null);
  let asked: Promise<void> | null = null;
  const load = () =>
    (asked ??= import("./agent-nodes").then(
      (module) => {
        drawn = module.agentNodes as unknown as Drawn;
      },
      () => {
        asked = null;
      },
    ));
</script>

<script lang="ts">
  let { id, data }: { id: string; data: { item: HomeNode } } = $props();
  if (!drawn) void load();
  const Node = $derived(drawn?.[data.item.kind]);
</script>

<!-- Any of the agent's nodes, drawn once its kinds are fetched. -->
{#if Node}<Node {id} {data} />{/if}
