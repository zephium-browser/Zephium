<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import * as m from "$shared/i18n/messages";
  import {
    commands,
    type TabSwitcherAction,
    type TabSwitcherEntry,
    type TabSwitcherState,
  } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import { Add01Icon, Cancel01Icon, Globe02Icon } from "@hugeicons/core-free-icons";

  // Mirrors the native plate (desktop/src/overlay/geometry.rs), which is
  // sized to the cards it shows: up to four across, or as many as the display
  // has room for, and three down, with the next row peeking in when there are
  // more.
  const COLUMNS = 4;
  const ROWS = 3;
  const CARD = 204;
  const CARD_HEIGHT = 156;
  const GAP = 4;
  const PAD = 12;
  const PEEK = 36;
  const PREVIEWS = COLUMNS * (ROWS + 1);

  // Native names the desk a page belongs to, where it has one.
  const under = (entry: TabSwitcherEntry) => entry.desk_name || entry.url_host;

  // A card with no picture yet is its site's mark on a plate tinted by it,
  // never blank. The tint is the mark's own colour, read once per raster.
  const tints = new WeakMap<ImageData, string | null>();
  function tint(image: ImageData | null): string | null {
    if (!image) return null;
    const known = tints.get(image);
    if (known !== undefined) return known;
    const data = image.data;
    let [r, g, b, n] = [0, 0, 0, 0];
    for (let at = 0; at + 3 < data.length; at += 4) {
      const [red, green, blue] = [data[at]!, data[at + 1]!, data[at + 2]!];
      if (data[at + 3]! < 160 || Math.max(red, green, blue) - Math.min(red, green, blue) < 24)
        continue;
      r += red;
      g += green;
      b += blue;
      n++;
    }
    const value = n ? `rgb(${Math.round(r / n)} ${Math.round(g / n)} ${Math.round(b / n)})` : null;
    tints.set(image, value);
    return value;
  }

  let {
    snapshot,
    frozen = false,
  }: {
    snapshot: TabSwitcherState;
    /** Leaving: the last state stays on screen while the window fades, and
     *  answers nothing. */
    frozen?: boolean;
  } = $props();
  let material = $state(document.documentElement.dataset.material ?? "none");
  $effect(() => {
    const observer = new MutationObserver(
      () => (material = document.documentElement.dataset.material ?? "none"),
    );
    observer.observe(document.documentElement, { attributeFilter: ["data-material"] });
    return () => observer.disconnect();
  });
  // Native draws the plate behind the cards where it has a material of its
  // own; otherwise the window is the plate and the page tints it.
  let detached = $derived(material === "liquid_glass" || material === "vibrancy");
  // The new tab card stands after the tabs, in the grid with them.
  let count = $derived(snapshot.entries.length + 1);
  // Native sized the window for as many columns as fit, so the same count
  // reads back from its width; the inset native may add stays under a card.
  let viewport = $state(window.innerWidth);
  let columns = $derived(
    viewport > 0
      ? Math.max(1, Math.min(COLUMNS, Math.floor((viewport - 2 * PAD + GAP) / (CARD + GAP))))
      : COLUMNS,
  );
  let across = $derived(Math.min(columns, count));
  let down = $derived(Math.min(ROWS, Math.ceil(count / columns)));
  let more = $derived(Math.ceil(count / columns) > ROWS);
  let plate = $derived({
    width: 2 * PAD + across * CARD + (across - 1) * GAP,
    height: 2 * PAD + down * CARD_HEIGHT + (down - 1) * GAP + (more ? GAP + PEEK : 0),
  });
  let above = $state(false);
  let below = $state(false);
  function edges() {
    if (!row) return;
    above = row.scrollTop > 1;
    below = row.scrollTop + row.clientHeight < row.scrollHeight - 1;
  }
  let failed = $state(false);
  let row = $state<HTMLElement>();
  let queue = Promise.resolve(true);
  let disposed = false;
  const visible = new SvelteSet<number>();
  let entryIds = $derived(snapshot.entries.map((entry) => entry.tab_id).join(":"));
  $effect(() => {
    const element = row;
    void entryIds;
    if (!element) return;
    let live = true;
    untrack(() => visible.clear());
    const observer = new IntersectionObserver(
      (changes) => {
        for (const change of changes) {
          const index = Number((change.target as HTMLElement).dataset.index);
          if (change.intersectionRatio <= 0.5) visible.delete(index);
        }
        for (const change of changes) {
          const index = Number((change.target as HTMLElement).dataset.index);
          if (change.intersectionRatio > 0.5 && visible.size < PREVIEWS) visible.add(index);
        }
      },
      { root: element, threshold: 0.5 },
    );
    void tick().then(() => {
      if (live && !disposed)
        element.querySelectorAll(".card[data-index]").forEach((card) => observer.observe(card));
    });
    return () => {
      live = false;
      observer.disconnect();
    };
  });
  // Scrolled by hand: scrollIntoView would also move the window's own
  // document, sliding cards off the plate native draws behind them.
  $effect(() => {
    const selected = snapshot.selected;
    void entryIds;
    void tick().then(() => {
      const card = row?.querySelector<HTMLElement>(`#switcher-${selected}`);
      if (disposed || !row || !card) return;
      const top = card.offsetTop - PAD;
      const bottom = card.offsetTop + card.offsetHeight + PAD - row.clientHeight;
      if (row.scrollTop > top) row.scrollTop = top;
      else if (row.scrollTop < bottom) row.scrollTop = bottom;
      edges();
    });
  });

  $effect(() => {
    const session = snapshot.session_id;
    untrack(() => {
      disposed = false;
      failed = false;
      void tick().then(() => {
        if (!disposed && snapshot.session_id === session) row?.focus();
      });
    });
    return () => {
      disposed = true;
    };
  });

  function send(intent: TabSwitcherAction) {
    const session = snapshot.session_id;
    queue = queue.then(async () => {
      if (disposed || session !== snapshot.session_id) return false;
      try {
        const accepted = await commands.tabSwitcherAction(session, intent);
        if (!disposed && session === snapshot.session_id) failed = !accepted;
        return accepted;
      } catch {
        if (!disposed && session === snapshot.session_id) failed = true;
        return false;
      }
    });
    return queue;
  }

  function keydown(event: KeyboardEvent) {
    if (frozen || isComposing(event)) return;
    const choices = snapshot.keyboard ? snapshot.entries.length : count;
    let intent: TabSwitcherAction | undefined;
    if (event.key === "Tab") intent = { type: "step", reverse: event.shiftKey };
    else if (event.key === "ArrowLeft" || event.key === "ArrowRight")
      intent = { type: "step", reverse: event.key === "ArrowLeft" };
    else if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      const index = snapshot.selected + (event.key === "ArrowUp" ? -across : across);
      if (index >= 0 && index < choices) intent = { type: "select", index };
      else intent = { type: "step", reverse: event.key === "ArrowUp" };
    } else if (event.key === "Escape") intent = { type: "cancel" };
    else if (event.key === "Enter") intent = { type: "commit" };
    else if (event.ctrlKey && event.key.toLowerCase() === "w") intent = { type: "close" };
    if (intent) {
      event.preventDefault();
      event.stopImmediatePropagation();
      void send(intent);
    }
  }
  function keyup(event: KeyboardEvent) {
    if (!frozen && event.key === "Control" && snapshot.keyboard) void send({ type: "commit" });
  }
  // A card names its tab, never its place: the selection may have moved by
  // the time the intent arrives.
  function choose(tab_id: string) {
    if (!frozen) void send({ type: "activate", tab_id });
  }
  function newTab() {
    if (!frozen) void send({ type: "new_tab" });
  }
  function closeTab(tab_id: string) {
    if (!frozen) void send({ type: "close_tab", tab_id });
  }
</script>

<svelte:window onkeydown={keydown} onkeyup={keyup} bind:innerWidth={viewport} />
<section aria-label={m.tab_switcher_title()} data-layout={detached ? "detached" : "fused"}>
  {#key snapshot.session_id}<div
      bind:this={row}
      class="cards"
      style:inline-size={detached ? `${plate.width}px` : undefined}
      style:block-size={detached ? `${plate.height}px` : undefined}
      style:--across={across}
      data-above={above || undefined}
      data-below={below || undefined}
      onscroll={edges}
      role="listbox"
      tabindex="0"
      aria-label={m.tab_switcher_title()}
      aria-activedescendant={`switcher-${snapshot.selected}`}
    >
      {#each snapshot.entries as entry, index (entry.tab_id)}
        {@const image = favicons.image(entry.favicon)}
        {@const plate = tint(image)}
        <div class="slot">
          <button
            id={`switcher-${index}`}
            class="card"
            data-index={index}
            type="button"
            role="option"
            tabindex="-1"
            aria-selected={index === snapshot.selected}
            aria-label={`${entry.title || entry.url_host} ${under(entry)}`}
            onclick={() => choose(entry.tab_id)}
            onauxclick={(event) => {
              if (event.button === 1) closeTab(entry.tab_id);
            }}
          >
            <span class="page">
              {#if entry.preview_url && visible.has(index)}<img
                  src={entry.preview_url}
                  alt=""
                  draggable="false"
                />{:else}<span class="blank" style:--plate-tint={plate}
                  ><FavIcon
                    size={32}
                    {image}
                    tone={favicons.tone(entry.favicon)}
                    fallback={Globe02Icon}
                  /></span
                >{/if}
            </span>
            <span class="caption">
              <span class="title">{entry.title || entry.url_host}</span>
              <span class="under">{under(entry)}</span>
            </span>
          </button>
          <button
            class="close"
            type="button"
            tabindex="-1"
            aria-label={m.close_tab()}
            onclick={() => closeTab(entry.tab_id)}
            ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
          >
        </div>
      {/each}
      <div class="slot">
        <button
          id={`switcher-${snapshot.entries.length}`}
          type="button"
          class="card new"
          role={snapshot.keyboard ? undefined : "option"}
          aria-selected={snapshot.keyboard
            ? undefined
            : snapshot.selected === snapshot.entries.length}
          tabindex="-1"
          onclick={newTab}
        >
          <span class="page"><span class="plus"><Icon icon={Add01Icon} size={22} /></span></span>
          <span class="caption"><span class="title">{m.new_tab()}</span></span>
        </button>
      </div>
    </div>{/key}
  {#if failed && !frozen}<p role="alert">{m.panel_action_failed()}</p>{/if}
</section>

<style>
  /* One plate, as wide as the cards on it: each card the top of its page as
     it was last seen, landscape like the page itself, its name under it. */
  section {
    position: fixed;
    inset: 0;
    display: grid;
    box-sizing: border-box;
    overflow: hidden;
    place-items: center;
    color: var(--color-text);
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: none;
    user-select: none;
  }

  /* Past the last full row the next one peeks in under a fade, and the top
     fades too once rows have scrolled away above. */
  .cards {
    display: grid;
    box-sizing: border-box;
    grid-template-columns: repeat(var(--across), 204px);
    align-content: start;
    max-inline-size: 100%;
    max-block-size: 100%;
    overflow: hidden auto;
    gap: 4px;
    padding: 12px;
    outline: none;
    overscroll-behavior: contain;
    scrollbar-width: none;
    animation: plate-in var(--motion-fast) var(--ease-out);
  }

  @keyframes plate-in {
    from {
      opacity: 0;
      scale: 0.98;
    }
  }

  .cards[data-below] {
    mask-image: var(--mask-fade-below);
  }

  .cards[data-above] {
    mask-image: var(--mask-fade-above);
  }

  .cards[data-above][data-below] {
    mask-image: var(--mask-fade-ends);
  }

  .cards::-webkit-scrollbar {
    display: none;
  }

  /* Without a native plate the window is the plate: the page tints all of it,
     and the system draws its rim. */
  [data-layout="fused"] {
    place-items: stretch;
  }

  [data-layout="fused"] .cards {
    inline-size: 100%;
    block-size: 100%;
    place-content: safe center;
    background: color-mix(in srgb, var(--color-chrome) var(--wash-launcher), transparent);
    box-shadow: inset 0 0 0 1px var(--color-border-strong);
  }

  :global(:root:is([data-material="acrylic"], [data-material="mica"])) .cards {
    box-shadow: none;
  }

  /* Each card stands in a slot that also holds its close control, which
     shows over the page's corner while the pointer is on the card. */

  /* Fixed, whatever the title: a long one ellipses inside its card. */
  .slot {
    position: relative;
    min-inline-size: 0;
    inline-size: 204px;
  }

  .close {
    position: absolute;
    inset-block-start: 12px;
    inset-inline-end: 12px;
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: color-mix(in srgb, var(--color-float) 86%, transparent);
    box-shadow: var(--shadow-raised);
    color: var(--color-muted);
    opacity: 0;
    scale: 0.85;
    backdrop-filter: blur(12px);
    transition:
      opacity var(--motion-instant) var(--ease-smooth),
      scale var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .close:hover {
    color: var(--color-text);
  }

  .slot:hover .close {
    opacity: 1;
    scale: 1;
  }

  /* A card is a plate the selection fills; the page sits inside it with the
     card's corner less its inset, and the card's with the plate's less its
     padding. */
  .card {
    display: flex;
    inline-size: 100%;
    flex-direction: column;
    box-sizing: border-box;
    min-inline-size: 0;
    gap: 6px;
    padding: 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-muted);
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .card[aria-selected="true"] {
    background: color-mix(in srgb, var(--color-text) 11%, transparent);
    color: var(--color-text);
  }

  .page {
    position: relative;
    display: block;
    overflow: hidden;
    block-size: 108px;
    border-radius: var(--radius-inset);
    background: var(--color-tile);
    box-shadow: var(--shadow-raised);
  }

  /* The new tab card: an empty page with a plus, quieter than the tabs. */
  .new .page {
    display: grid;
    place-items: center;
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--color-border-strong);
  }

  .plus {
    display: grid;
    place-items: center;
    inline-size: 44px;
    block-size: 44px;
    border-radius: var(--radius-capsule);
    background: color-mix(in srgb, var(--color-text) 7%, transparent);
    color: var(--color-muted);
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .new:hover .plus {
    background: color-mix(in srgb, var(--color-text) 12%, transparent);
    color: var(--color-text);
  }

  img {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    object-position: top center;
  }

  /* A tab not seen since it slept has no picture: its mark on a plate
     tinted by the mark stands in for one. */
  .blank {
    display: grid;
    block-size: 100%;
    background: color-mix(in srgb, var(--plate-tint, var(--color-text)) 12%, var(--color-tile));
    place-items: center;
  }

  .caption {
    display: grid;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .title,
  .under {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    font-size: 12px;
    font-weight: 600;
    line-height: 16px;
  }

  .under {
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  p {
    position: absolute;
    inset-block-end: 4px;
    margin: 0;
    color: var(--color-danger);
    font-size: 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .cards {
      animation: none;
    }

    .card,
    .close {
      transition: none;
    }
  }
</style>
