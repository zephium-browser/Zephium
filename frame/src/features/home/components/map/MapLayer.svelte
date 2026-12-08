<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { untrack } from "svelte";
  import type { IconRef } from "$shared/ipc/bindings";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { cardId } from "../../lib/map/subs";
  import { clearRoom, placeCard } from "../../lib/map/place";
  import { MAP } from "../../lib/map/size";
  import DestinationCard from "./DestinationCard.svelte";
  const loadLook = () => import("./QuickLook.svelte");
  const OVER = "[data-desk-foot], .browser-sidebar";
  const TYPING = "input, textarea, select, button, a, [contenteditable], [role='dialog']";

  let {
    host,
    layer,
    bounds,
    room = null,
    behind,
    icon,
  }: {
    host: MapHost;
    /** What the card is placed in: its coordinates are this element's. */
    layer: HTMLElement | null;
    /** The desk's visible rect on screen, clear of the field's band. */
    bounds: DOMRect | null;
    /** Where a card may stand: the desk clear of the field and the foot; else `bounds`. */
    room?: DOMRect | null;
    behind: HTMLElement | null;
    icon: (ref: IconRef | null) => ImageData | null;
  } = $props();

  let card = $derived(host.shown());
  let found = $derived(card ? host.find(card.search, card.id) : null);
  let height = $state<number>(MAP.card.maxHeight);
  // Where the card stands is fixed by its node as it shows, never by the pointer.
  let anchor = $state.raw<{
    key: string;
    node: DOMRect;
    others: DOMRect[];
    room: DOMRect;
    layer: DOMRect;
  } | null>(null);
  /** The room less what stands over the desk: its tools and island at the foot, the left side. */
  function clear(room: DOMRect): DOMRect {
    const over = [...document.querySelectorAll<HTMLElement>(OVER)].map((one) =>
      one.getBoundingClientRect(),
    );
    const { x, y, width, height } = clearRoom(room, over);
    return new DOMRect(x, y, width, height);
  }
  // The quick look stands clear of the same things, measured as it opens.
  let lookRoom = $state.raw<DOMRect | null>(null);
  $effect(() => {
    const open = host.look;
    const room = bounds;
    untrack(() => (lookRoom = open && room ? clear(room) : null));
  });
  $effect(() => {
    const shown = card;
    untrack(() => {
      if (!shown || !layer || !bounds) return (anchor = null);
      const key = cardId(shown.search, shown.id);
      if (anchor?.key === key) return;
      const node = document.querySelector<HTMLElement>(`[data-card-id="${CSS.escape(key)}"]`);
      if (!node) return host.hide();
      height = MAP.card.maxHeight;
      const piece = node.closest(".map-piece") ?? node;
      const others = [...(node.closest(".map")?.querySelectorAll(".map-piece, .plate") ?? [])]
        .filter((one) => one !== piece)
        .map((one) => one.getBoundingClientRect());
      anchor = {
        key,
        node: node.getBoundingClientRect(),
        others,
        room: clear(room ?? bounds),
        layer: layer.getBoundingClientRect(),
      };
    });
  });
  let place = $derived.by(() => {
    if (!anchor) return null;
    const { node, others, room: clear, layer: at } = anchor;
    // The side is chosen for the tallest card, so learning its height never moves it across.
    const side = placeCard(node, clear, MAP.card.maxHeight, others);
    const placed = placeCard(node, clear, height, others);
    return { ...side, x: side.x - at.left, y: placed.y - at.top, maxHeight: placed.maxHeight };
  });
  // The desk moving under it lets it go; crossing toward it keeps it.
  $effect(() => {
    if (!card) return;
    const away = () => host.hide();
    window.addEventListener("wheel", away, { passive: true, capture: true });
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("wheel", away, { capture: true });
      window.removeEventListener("blur", away);
    };
  });
  let cardElement = $state<HTMLElement>();
  $effect(() => {
    if (host.card.mode !== "leaving") return;
    const follow = (event: PointerEvent) =>
      host.move(
        { x: event.clientX, y: event.clientY },
        cardElement?.querySelector(".card")?.getBoundingClientRect() ?? null,
      );
    window.addEventListener("pointermove", follow, { passive: true });
    return () => window.removeEventListener("pointermove", follow);
  });

  // The card's keys reach the destination the pointer rests on: Enter opens it, Space looks at
  // it and Esc lets the card go. A focused node takes its own keys first.
  function keys(event: KeyboardEvent) {
    if (event.defaultPrevented || event.repeat || isComposing(event) || host.look) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    if (event.key !== " " && event.key !== "Enter" && event.key !== "Escape") return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest(TYPING)) return;
    const aimed = host.aimed();
    if (!aimed || !host.find(aimed.search, aimed.id)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      host.hide();
    } else if (event.key === " ") {
      event.preventDefault();
      host.toggleLook(aimed.search, aimed.id);
    } else if (host.shown()) {
      event.preventDefault();
      host.open(aimed.search, aimed.id);
    }
  }

  let look = $derived(host.look ? host.find(host.look.search, host.look.id) : null);
  let reading = $derived(look ? host.domain.reading(look.map.id, look.destination.id) : null);
</script>

<svelte:window onkeydown={keys} />

<div class="map-layer" bind:this={cardElement}>
  {#if found && place}
    {#key anchor?.key}
      <DestinationCard
        {host}
        search={found.map}
        destination={found.destination}
        x={place.x}
        y={place.y}
        width={place.width}
        side={place.side}
        maxHeight={place.maxHeight}
        {icon}
        onheight={(value) => (height = value || MAP.card.maxHeight)}
      />
    {/key}
  {/if}
</div>
{#if look && lookRoom}
  {#await loadLook() then { default: QuickLook }}
    <QuickLook
      {host}
      search={look.map}
      destination={look.destination}
      {reading}
      bounds={lookRoom}
      {behind}
      {icon}
    />
  {/await}
{/if}

<style>
  .map-layer {
    position: absolute;
    inset: 0;
    z-index: 4;
    pointer-events: none;
  }
</style>
