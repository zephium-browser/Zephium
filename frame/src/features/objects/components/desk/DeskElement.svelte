<script module lang="ts">
  // Only what a person puts on the desk is drawn here: a checklist, a table or a calendar.
  const LOADERS = {
    list: () => import("../full/List.svelte"),
    plan: () => import("../full/Plan.svelte"),
  };
  const table = () => import("../full/TableBlock.svelte");
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import type { DeskElement } from "$domain/desks";
  import type { NoteSession } from "$domain/notes";
  import type { OwnedObjects } from "$domain/resources";
  import type { ObjectActions } from "../../lib/types";
  import { deskView } from "../../lib/desk";
  import RenderMade from "../full/RenderMade.svelte";
  import Note from "../full/Note.svelte";

  let {
    element,
    owned,
    notes,
    fresh = false,
  }: {
    element: DeskElement;
    owned: OwnedObjects | null;
    notes: NoteSession | null;
    /** Just put down: the keyboard goes into it, ready to type. */
    fresh?: boolean;
  } = $props();

  let root = $state<HTMLElement>();
  const record = $derived(element.kind === "note" ? undefined : owned?.get(element.resource));
  const view = $derived(
    record ? deskView({ id: element.resource, title: "", data: record.data }) : null,
  );
  const actions: ObjectActions = {
    edit(id, change) {
      const current = owned?.get(id);
      if (current) owned?.update(id, change(current.data));
    },
  };

  // A note is read once it is drawn, and only the open one is ever written.
  let markdown = $state<string | null>(null);
  let unread = $state(false);
  let read = false;
  let alive = true;
  onMount(() => () => (alive = false));
  $effect(() => {
    const session = notes;
    if (element.kind !== "note" || !session || read) return;
    read = true;
    const id = element.resource;
    void session
      .start()
      .then(() => session.markdownOf(id))
      .then((text) => {
        if (!alive) return;
        markdown = text;
        unread = text === null;
      });
  });
  const noteActions: ObjectActions = {
    write(id, text) {
      markdown = text;
      const session = notes;
      if (!session) return;
      void (async () => {
        if (session.note?.id !== id && !(await session.open(id))) return;
        session.edit(text);
        await session.flush();
      })();
    },
  };

  // Ready to type: the first thing to write into, or the way to a first row.
  let entered = false;
  let frame = 0;
  onMount(() => () => cancelAnimationFrame(frame));
  $effect(() => {
    if (!fresh || entered || element.kind === "note" || !view || !root) return;
    entered = true;
    let tries = 0;
    const enter = () => {
      const into = root?.querySelector<HTMLElement>(
        element.kind === "table" ? "[data-cell]" : "input[placeholder]",
      );
      const start = root?.querySelector<HTMLButtonElement>("button.new");
      if (into) into.focus({ preventScroll: true });
      else if (start) start.click();
      else if (++tries < 30) frame = requestAnimationFrame(enter);
    };
    frame = requestAnimationFrame(enter);
  });
</script>

<div class="desk-element" bind:this={root} data-kind={element.kind}>
  {#if element.kind === "note"}
    {#if markdown !== null}<Note
        object={{ id: element.resource, kind: "note", title: element.title, markdown }}
        actions={noteActions}
        titled
        start={fresh}
      />{:else if unread}<p class="quiet">{m.agent_made_unreadable()}</p>{/if}
  {:else if view}<RenderMade
      object={view}
      loaders={LOADERS}
      {table}
      {actions}
    />{:else if owned && owned.read(element.resource)}<p class="quiet">
      {m.agent_made_unreadable()}
    </p>{/if}
</div>

<style>
  .desk-element {
    --object-plate: transparent;
    --object-plate-shadow: none;
    --object-plate-pad: 0;

    min-inline-size: 0;
  }

  .quiet {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-label);
  }
</style>
