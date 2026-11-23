<script module lang="ts">
  import type { Component } from "svelte";
  import type { MadeKind } from "../../lib/types";
  type Renderer = Component<Record<string, unknown>>;
  /** Each kind's renderer is its own chunk, fetched the first time one is shown. */
  const LOADERS: Record<Exclude<MadeKind, "reply">, () => Promise<{ default: unknown }>> = {
    plot: () => import("./Plot.svelte"),
    sheet: () => import("./Sheet.svelte"),
    picks: () => import("./Picks.svelte"),
    plan: () => import("./Plan.svelte"),
    list: () => import("./List.svelte"),
    diagram: () => import("./Diagram.svelte"),
    code: () => import("./Code.svelte"),
    diff: () => import("./Diff.svelte"),
    document: () => import("./Document.svelte"),
    draft: () => import("./Draft.svelte"),
    media: () => import("./Media.svelte"),
    project: () => import("./Project.svelte"),
    subject: () => import("./Subject.svelte"),
  };
  const loaded: Partial<Record<MadeKind, Renderer>> = {};
</script>

<script lang="ts">
  import type { MadeView, ObjectActions } from "../../lib/types";
  import Reply from "./Reply.svelte";
  /** One made thing, read whole. */
  let {
    object,
    actions = {},
    centre = false,
  }: {
    object: MadeView;
    actions?: ObjectActions;
    /** Opened at reading size: its whole reading or editing surface. */
    centre?: boolean;
  } = $props();
  let Drawn = $state.raw<Renderer | null>(null);
  $effect(() => {
    const kind = object.kind;
    if (kind === "reply") return;
    const known = loaded[kind];
    if (known) {
      Drawn = known;
      return;
    }
    Drawn = null;
    let current = true;
    void LOADERS[kind]().then((module) => {
      const renderer = module.default as Renderer;
      loaded[kind] = renderer;
      if (current) Drawn = renderer;
    });
    return () => {
      current = false;
    };
  });
</script>

{#if object.kind === "reply"}<Reply {object} {centre} />
{:else if object.kind === "sheet" && actions.edit}{#await import("./TableBlock.svelte") then block}<block.default
      {object}
      {actions}
    />{/await}
{:else if Drawn}<Drawn {object} {actions} {centre} />{/if}
