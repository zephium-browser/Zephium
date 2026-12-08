<script module lang="ts">
  import type { Component } from "svelte";

  type Renderer = Component<Record<string, unknown>>;
  type Loader = () => Promise<{ default: unknown }>;
  const loaded = new WeakMap<Loader, Renderer>();
</script>

<script lang="ts">
  import type { MadeKind, MadeView, ObjectActions } from "../../lib/types";
  import Reply from "./Reply.svelte";
  let {
    object,
    loaders,
    table,
    actions = {},
    centre = false,
  }: {
    object: MadeView;
    loaders: Partial<Record<Exclude<MadeKind, "reply">, Loader>>;
    table?: Loader;
    actions?: ObjectActions;
    /** Opened at reading size: its whole reading or editing surface. */
    centre?: boolean;
  } = $props();
  let Drawn = $state.raw<Renderer | null>(null);
  $effect(() => {
    const kind = object.kind;
    if (kind === "reply") return;
    const load = loaders[kind];
    if (!load) return;
    const known = loaded.get(load);
    if (known) {
      Drawn = known;
      return;
    }
    Drawn = null;
    let current = true;
    void load().then((module) => {
      const renderer = module.default as Renderer;
      loaded.set(load, renderer);
      if (current) Drawn = renderer;
    });
    return () => {
      current = false;
    };
  });
</script>

{#if object.kind === "reply"}<Reply {object} {actions} {centre} />
{:else if object.kind === "sheet" && actions.edit && table}{#await table() then block}
    {@const Table = block.default as Renderer}
    <Table {object} {actions} />
  {/await}
{:else if Drawn}<Drawn {object} {actions} {centre} />{/if}
