<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import type { DeskDestination } from "$shared/ipc/bindings";
  import ListRow from "$shared/ui/ListRow";
  import SearchField from "$shared/ui/SearchField";
  import { deskChangeRefusal, deskLabel, desks, matching, type DeskMoveAsk } from "$domain/desks";
  import { deskState } from "../lib/overview.svelte";
  import { deskToast } from "$session/desk-toast.svelte";
  import "$shared/ui/Menu/surface.css";

  const ask = $derived(desks.moving);
  let query = $state("");
  let active = $state(0);
  let busy = $state(false);
  let trouble = $state<string | null>(null);
  let field = $state<HTMLInputElement>();

  const words = $derived(query.replace(/\s+/gu, " ").trim());
  const targets = $derived(
    ask ? matching(desks.listed, query).filter((one) => one.id !== ask.from) : [],
  );
  type Stop = { key: string; to: DeskDestination; label: string; name: string };
  const stops: Stop[] = $derived([
    ...targets.map((desk) => ({
      key: desk.id,
      to: { kind: "desk" as const, id: desk.id },
      label: deskLabel(desk),
      name: deskLabel(desk),
    })),
    {
      key: "new",
      to: { kind: "new" as const, title: words },
      label: words ? m.desks_new_named({ name: words }) : m.desks_move_new(),
      name: words || m.desks_new(),
    },
  ]);

  const activeKey = $derived(stops[active]?.key);

  let seen = 0;
  $effect.pre(() => {
    if (!ask || ask.serial === seen) return;
    seen = ask.serial;
    query = "";
    active = 0;
    trouble = null;
    busy = false;
  });

  const EDGE = 10;
  const WIDTH = 264;
  let height = $state(0);
  let panel = $state<HTMLElement>();
  /** Opens beside the point asked from, kept inside the window. */
  const place = $derived.by(() => {
    if (!ask) return { x: 0, y: 0 };
    const x = Math.min(Math.max(EDGE, ask.at.x), window.innerWidth - WIDTH - EDGE);
    const below = ask.at.y + 4;
    const y = below + height + EDGE > window.innerHeight ? ask.at.y - height - 4 : below;
    return { x, y: Math.max(EDGE, y) };
  });

  /** Floats over the window as a menu does, outside any clipped or tinted box. */
  const toBody = (node: HTMLElement) => {
    document.body.append(node);
    return () => node.remove();
  };

  function close() {
    if (desks.moving?.serial === ask?.serial) desks.moving = null;
  }

  $effect(() => {
    if (!ask) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    void tick().then(() => field?.focus());
    const away = (event: PointerEvent) => {
      if (event.target instanceof Node && panel?.contains(event.target)) return;
      close();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isComposing(event)) return;
      event.preventDefault();
      event.stopPropagation();
      close();
    };
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", escape, true);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", escape, true);
      if (before?.isConnected) before.focus({ preventScroll: true });
    };
  });

  async function pick(stop: Stop) {
    const current: DeskMoveAsk | null = ask;
    if (!current || busy) return;
    busy = true;
    trouble = null;
    const done = await desks.move(current.from, stop.to, current.items);
    if (desks.moving?.serial !== current.serial) return;
    busy = false;
    if (!done.ok) {
      if ("refusal" in done) trouble = deskChangeRefusal(done.refusal, stop.name);
      return;
    }
    desks.moving = null;
    deskToast.say(
      m.desks_moved({ name: stop.name }),
      async () => (await desks.move(done.to, { kind: "desk", id: current.from }, current.items)).ok,
    );
  }

  function keys(event: KeyboardEvent) {
    if (isComposing(event)) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const by = event.key === "ArrowDown" ? 1 : -1;
      active = Math.max(0, Math.min(stops.length - 1, active + by));
      void tick().then(() =>
        document
          .getElementById(`desk-move-${stops[active]?.key}`)
          ?.scrollIntoView({ block: "nearest" }),
      );
    } else if (event.key === "Enter") {
      event.preventDefault();
      const stop = stops[active];
      if (stop) void pick(stop);
    }
  }
</script>

{#if ask}<div
    {@attach toBody}
    bind:this={panel}
    bind:offsetHeight={height}
    class="ui-menu move"
    role="dialog"
    aria-label={m.desks_move_what({ what: ask.label })}
    style:left={`${place.x}px`}
    style:top={`${place.y}px`}
  >
    <p class="what" dir="auto">{m.desks_move_what({ what: ask.label })}</p>
    <SearchField
      label={m.desks_find()}
      placeholder={m.desks_find()}
      bind:ref={field}
      bind:value={query}
      oninput={() => (active = 0)}
      inputProps={{
        role: "combobox",
        "aria-expanded": true,
        "aria-controls": "desk-move-list",
        "aria-activedescendant": activeKey ? `desk-move-${activeKey}` : undefined,
        onkeydown: keys,
      }}
    />
    <ul id="desk-move-list" role="listbox" aria-label={m.desks_move_title()} aria-busy={busy}>
      {#each stops as stop, index (stop.key)}
        {@const live = stop.to.kind === "desk" ? deskState({ id: stop.key, front: false }) : null}
        {#if stop.to.kind === "new"}<li class="rule" role="separator"></li>{/if}
        <li
          id={`desk-move-${stop.key}`}
          role="option"
          aria-selected={index === active}
          onpointermove={() => (active = index)}
        >
          <ListRow
            label={stop.label}
            description={live === "running"
              ? m.desks_running()
              : live === "waiting"
                ? m.desks_waiting()
                : undefined}
            size="compact"
            tabindex={-1}
            disabled={busy}
            onclick={() => void pick(stop)}
          />
        </li>
      {/each}
    </ul>
    {#if trouble}<p class="trouble" role="status">{trouble}</p>{/if}
  </div>{/if}

<style>
  .move {
    position: fixed;
    display: flex;
    flex-direction: column;
    gap: 6px;
    inline-size: 264px;
    animation: move-in var(--motion-fast) var(--ease-out);
  }

  @keyframes move-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .move {
      animation: none;
    }
  }

  .what {
    margin: 2px 6px 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  ul {
    display: flex;
    flex-direction: column;
    max-block-size: 248px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    border-radius: var(--radius-control);
  }

  li[aria-selected="true"] {
    background: var(--color-fill-hover);
  }

  .rule {
    block-size: 1px;
    margin: 4px 6px;
    background: var(--color-border);
  }

  .trouble {
    margin: 0 6px 2px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
  }
</style>
