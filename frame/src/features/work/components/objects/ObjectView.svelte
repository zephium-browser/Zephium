<script module lang="ts">
  import type { Component } from "svelte";
  import { loadNote } from "$features/objects";
  type Renderer = Component<Record<string, unknown>>;
  type Held = "page" | "note" | "file" | "folder";
  /** Each kind's renderer is its own chunk, fetched the first time the canvas shows one. */
  const LOADERS: Record<Held, () => Promise<{ default: unknown }>> = {
    page: () => import("./Page.svelte"),
    note: loadNote,
    file: () => import("./File.svelte"),
    folder: () => import("./Folder.svelte"),
  };
  const loaded: Partial<Record<Held, Renderer>> = {};
  const held = (kind: string): kind is Held => kind in LOADERS;
</script>

<script lang="ts">
  import { setContext } from "svelte";
  import { MadeObject, objectFoot, objectPage, type MadeView } from "$features/objects";
  import type { ObjectActions, ObjectView } from "../../lib/board/types";
  import MakeTasks from "../board/MakeTasks.svelte";
  import PageFace from "../run/PageFace.svelte";
  /** One canvas object, drawn the same at every zoom. */
  let {
    object,
    actions = {},
    centre = false,
  }: {
    object: ObjectView;
    actions?: ObjectActions;
    /** The object opened in the centre: its whole reading or editing surface. */
    centre?: boolean;
  } = $props();
  setContext(objectFoot, foot);
  setContext(objectPage, page);
  let Drawn = $state.raw<Renderer | null>(null);
  $effect(() => {
    const kind = object.kind;
    if (!held(kind)) return;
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

{#snippet foot(id: string)}<MakeTasks {id} />{/snippet}
{#snippet page(from: { url: string; title: string; frame: string | null })}<PageFace
    url={from.url}
    title={from.title}
    frame={from.frame}
  />{/snippet}

{#if object.updated && !centre}<p class="revision">{object.updated}</p>{/if}
{#if held(object.kind)}{#if Drawn}<Drawn {object} {actions} {centre} />{/if}
{:else}<MadeObject object={object as MadeView} {actions} {centre} />{/if}

<style>
  .revision {
    margin: 0 0 4px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }
</style>
