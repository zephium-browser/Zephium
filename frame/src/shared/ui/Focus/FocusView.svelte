<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import ArrowExpand01Icon from "@hugeicons/core-free-icons/ArrowExpand01Icon";
  import ArrowShrink02Icon from "@hugeicons/core-free-icons/ArrowShrink02Icon";
  import Cancel01Icon from "@hugeicons/core-free-icons/Cancel01Icon";
  import Icon from "$shared/ui/Icon";
  import { isComposing } from "$shared/lib/keyboard";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import { focusFrame, keepClear, type FocusFrame, type FocusSize } from "./geometry";
  import {
    claimCentre,
    ghostOf,
    placeAt,
    rememberSize,
    rememberedSize,
    returnTarget,
    sourceElement,
    stops,
  } from "./focus-morph";

  let {
    source = null,
    origin = null,
    bounds,
    preferred = { width: 720, height: 520 },
    kind = "",
    size,
    hug = true,
    flush = false,
    behind = null,
    title,
    onclose,
    onsize,
    children,
  }: {
    /** The `data-card-id` of what it grows out of and folds back into. */
    source?: string | null;
    /** Where it was opened, for a source with no id: the element drawn there is found. */
    origin?: DOMRect | null;
    /** The visible rect of what it stands over; the scrim covers exactly this. */
    bounds: DOMRect;
    /** The widest and tallest the kind reads at; regular never comes closer than 48 px to an edge. */
    preferred?: { width: number; height: number };
    /** Names the kind, so the size chosen is kept for the next one of it in this window. */
    kind?: string;
    /** The size it opens at; the last one chosen for its kind otherwise. */
    size?: FocusSize;
    /** As tall as what it holds, up to its size; false fills it (a picture, an editor). */
    hug?: boolean;
    /** The content draws its own edges: no padding in the well. */
    flush?: boolean;
    /** Made inert while the view is open, so nothing behind it takes a click or a Tab. */
    behind?: HTMLElement | null;
    /** The view's accessible name. */
    title: string;
    /** Called once it has folded away; the host then stops drawing it. */
    onclose: () => void;
    onsize?: (size: FocusSize) => void;
    /** Starts with a FocusHeader, which leaves room for the view's own controls. */
    children: Snippet;
  } = $props();

  let current = $state<FocusSize>(untrack(() => size ?? rememberedSize(kind)));
  let natural = $state(0);
  /** Chrome its owner marks `data-focus-clear` stays in sight: the view keeps to the room between. */
  const CHROME = "[data-focus-clear]";
  const roomIn = (within: DOMRect): FocusFrame =>
    keepClear(
      within,
      [...document.querySelectorAll(CHROME)].flatMap((element) => {
        const box = element.getBoundingClientRect();
        return box.width > 0 && box.height > 0 ? [box] : [];
      }),
    );
  let room = $state.raw<FocusFrame>(untrack(() => roomIn(bounds)));
  $effect(() => {
    const within = bounds;
    const measure = () => {
      const next = roomIn(within);
      if (
        next.top !== room.top ||
        next.height !== room.height ||
        next.left !== room.left ||
        next.width !== room.width
      )
        room = next;
    };
    untrack(measure);
    const watch = new ResizeObserver(measure);
    for (const element of document.querySelectorAll(CHROME)) watch.observe(element);
    return () => watch.disconnect();
  });
  const frame = $derived(focusFrame(room, preferred, current, hug && natural ? natural : null));

  let panel = $state<HTMLElement>();
  let face = $state<HTMLElement>();
  let scrim = $state<HTMLElement>();
  let well = $state<HTMLElement>();
  let inner = $state<HTMLElement>();
  let scrolled = $state(false);
  /** Hidden until the morph has taken its first picture of the source. */
  let shown = $state(false);
  let closing = false;
  let gone = false;
  let card: HTMLElement | null = null;
  let ghost: HTMLElement | null = null;
  const MORPH = "focus-morph";
  const RETURN = "focus-return";
  const RESIZE = "focus-resize";
  const OPEN = "focus-open";
  const root = document.documentElement;
  /** Where focus was when it opened. */
  const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;

  $effect(() => {
    const element = inner;
    if (!element || !hug) return;
    const observer = new ResizeObserver(() => {
      const style = getComputedStyle(element.parentElement!);
      natural =
        element.offsetHeight +
        Number.parseFloat(style.paddingBlockStart) +
        Number.parseFloat(style.paddingBlockEnd);
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  let inerted: HTMLElement | null = null;
  $effect(() => {
    const element = behind;
    if (!element || element.inert) return;
    element.inert = true;
    inerted = element;
    return () => {
      element.inert = false;
      if (inerted === element) inerted = null;
    };
  });

  const frameOrTimeout = () =>
    new Promise<void>((done) => {
      requestAnimationFrame(() => done());
      setTimeout(done, 34);
    });
  /** A lazily drawn body has a frame or two to arrive before the morph takes its picture. */
  async function measured() {
    if (!hug) return;
    const started = performance.now();
    let last = -1;
    while (performance.now() - started < 120) {
      await frameOrTimeout();
      if (natural && natural === last) return;
      last = natural;
    }
  }

  const morphs = () => typeof document.startViewTransition === "function";
  const rect = () => new DOMRect(frame.left, frame.top, frame.width, frame.height);
  /** The panel's own box laid over another rect. */
  const onto = (target: DOMRect) =>
    `translate(${target.left - frame.left}px, ${target.top - frame.top}px) scale(${target.width / frame.width}, ${target.height / frame.height})`;
  const near = () => `translate(${frame.width * 0.02}px, ${frame.height * 0.02}px) scale(0.96)`;

  function release() {
    if (card) {
      card.style.visibility = "";
      card.style.viewTransitionName = "";
    }
    ghost?.remove();
    ghost = null;
    root.classList.remove(MORPH, RETURN, RESIZE);
  }

  /** The first control inside takes focus, unless the content already took it. */
  function settleFocus() {
    if (closing || !panel || !well) return;
    const active = document.activeElement;
    if (active && panel.contains(active)) return;
    if (active && active !== document.body && active !== before && active.isConnected) return;
    (stops(well)[0] ?? well).focus({ preventScroll: true });
  }

  function fadeIn() {
    shown = true;
    void tick().then(() => {
      settleFocus();
      const reduced = reducedMotion();
      const timing = {
        duration: duration(reduced ? "fast" : "slow"),
        easing: easing(reduced ? "out" : "emphasized"),
      };
      panel?.animate(
        reduced
          ? [{ opacity: 0 }, { opacity: 1 }]
          : [
              { opacity: 0, transform: near() },
              { opacity: 1, transform: "none" },
            ],
        timing,
      );
      scrim?.animate([{ opacity: 0 }, { opacity: 1 }], timing);
    });
  }

  function arrive() {
    card = sourceElement(source, origin);
    if (reducedMotion() || !card) return fadeIn();
    const from = card;
    if (morphs()) {
      root.classList.add(MORPH);
      from.style.viewTransitionName = "focus-view";
      const transition = document.startViewTransition(async () => {
        from.style.viewTransitionName = "";
        from.style.visibility = "hidden";
        shown = true;
        await tick();
      });
      void transition.finished.finally(() => {
        root.classList.remove(MORPH);
        settleFocus();
      });
      return;
    }
    const start = from.getBoundingClientRect();
    from.style.visibility = "hidden";
    shown = true;
    void tick().then(() => {
      if (!panel || !face) return;
      settleFocus();
      const slow = duration("slow");
      const curve = easing("emphasized");
      panel.animate([{ transform: onto(start) }, { transform: "none" }], {
        duration: slow,
        easing: curve,
      });
      face.animate([{ opacity: 0 }, { opacity: 0, offset: 1 / 3 }, { opacity: 1 }], slow);
      scrim?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: slow, easing: curve });
      const clone = (ghost = ghostOf(from));
      clone.animate([{ transform: placeAt(from, start) }, { transform: placeAt(from, rect()) }], {
        duration: slow,
        easing: curve,
      });
      void clone
        .animate([{ opacity: 1 }, { opacity: 0 }], { duration: slow / 3, fill: "forwards" })
        .finished.then(() => {
          clone.remove();
          if (ghost === clone) ghost = null;
        });
    });
  }

  /** Another thing opened in the same view: the old source is drawn again, the new face fades in. */
  let shownSource = untrack(() => source);
  $effect(() => {
    const next = source;
    if (next === shownSource) return;
    shownSource = next;
    untrack(() => {
      if (!shown || closing) return;
      if (card) {
        card.style.visibility = "";
        card.style.viewTransitionName = "";
      }
      card = sourceElement(next, null);
      if (card) card.style.visibility = "hidden";
      well?.scrollTo({ top: 0 });
      face?.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: duration(reducedMotion() ? "fast" : "base"),
        easing: easing("out"),
      });
    });
  });

  onMount(() => {
    root.classList.add(OPEN);
    const yieldCentre = claimCentre(() => {
      if (gone || closing) return;
      closing = true;
      release();
      onclose();
    });
    void measured().then(() => {
      if (!gone && !closing) arrive();
    });
    return () => {
      gone = true;
      yieldCentre();
      root.classList.remove(OPEN);
      const target = returnTarget(card ?? sourceElement(shownSource, null), before);
      release();
      if (inerted) inerted.inert = false;
      const active = document.activeElement;
      const lost = !active || active === document.body || !active.isConnected;
      if (lost) target?.focus({ preventScroll: true });
    };
  });

  /** Regular or large, from the button or ⌘= and ⌘-. */
  function resize(next: FocusSize) {
    if (next === current || closing) return;
    rememberSize(kind, next);
    onsize?.(next);
    if (!shown || reducedMotion() || !morphs()) {
      current = next;
      return;
    }
    root.classList.add(RESIZE);
    try {
      const transition = document.startViewTransition(async () => {
        current = next;
        await tick();
      });
      void transition.finished.finally(() => root.classList.remove(RESIZE));
    } catch {
      current = next;
      root.classList.remove(RESIZE);
    }
  }

  /** Folds back into its source, wherever it sits now; then the host stops drawing it. */
  export function close() {
    if (closing) return;
    closing = true;
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      release();
      onclose();
    };
    const target = card?.isConnected ? card : sourceElement(source, origin);
    const element = panel;
    if (!element || !shown) return finish();
    const reduced = reducedMotion();
    const base = duration(reduced ? "fast" : "base");
    const exit = { duration: base, easing: easing("exit"), fill: "forwards" as const };
    setTimeout(finish, base + 200);
    if (reduced || !target) {
      element.animate(
        reduced
          ? [{ opacity: 1 }, { opacity: 0 }]
          : [
              { opacity: 1, transform: "none" },
              { opacity: 0, transform: near() },
            ],
        exit,
      );
      void (scrim ?? element)
        .animate([{ opacity: 1 }, { opacity: 0 }], exit)
        .finished.then(finish, finish);
      return;
    }
    card = target;
    if (morphs()) {
      root.classList.add(RETURN);
      try {
        const transition = document.startViewTransition(async () => {
          shown = false;
          target.style.visibility = "";
          target.style.viewTransitionName = "focus-view";
          await tick();
        });
        void transition.finished.finally(finish);
      } catch {
        finish();
      }
      return;
    }
    target.style.visibility = "";
    const end = target.getBoundingClientRect();
    target.style.visibility = "hidden";
    element.animate([{ transform: "none" }, { transform: onto(end) }], exit);
    face?.animate([{ opacity: 1 }, { opacity: 0, offset: 1 / 3 }, { opacity: 0 }], {
      duration: base,
      fill: "forwards",
    });
    scrim?.animate([{ opacity: 1 }, { opacity: 0 }], exit);
    const clone = (ghost = ghostOf(target));
    clone.style.opacity = "0";
    clone.animate(
      [{ transform: placeAt(target, rect()) }, { transform: placeAt(target, end) }],
      exit,
    );
    void clone
      .animate([{ opacity: 0 }, { opacity: 0, offset: 1 / 3 }, { opacity: 1 }], {
        duration: base,
        fill: "forwards",
      })
      .finished.then(finish, finish);
  }

  function keys(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    if (!(IS_MAC ? event.metaKey : event.ctrlKey) || event.altKey) return;
    const next =
      event.key === "=" || event.key === "+" ? "large" : event.key === "-" ? "regular" : null;
    if (!next) return;
    event.preventDefault();
    resize(next);
  }

  /** Modal: Tab walks round what the view holds and never onto the desk behind. */
  function contain(event: KeyboardEvent) {
    if (event.key !== "Tab" || event.defaultPrevented || !panel) return;
    const all = stops(panel);
    event.preventDefault();
    if (!all.length) return;
    // WebKit's own Tab skips buttons unless keyboard navigation is on; the view walks them all.
    const at = all.indexOf(document.activeElement as HTMLElement);
    const step = event.shiftKey ? -1 : 1;
    const next = at < 0 ? (event.shiftKey ? all.length - 1 : 0) : at + step;
    all[(next + all.length) % all.length]!.focus();
  }

  const large = $derived(current === "large");
  const sizeKeys = $derived(`${IS_MAC ? "⌘" : "Ctrl+"}${large ? "-" : "="}`);
</script>

<svelte:window onkeydown={keys} />
<div
  class="scrim"
  class:shown
  role="presentation"
  bind:this={scrim}
  style:inset={`${bounds.top}px auto auto ${bounds.left}px`}
  style:inline-size={`${bounds.width}px`}
  style:block-size={`${bounds.height}px`}
  onpointerdown={(event) => {
    if (event.target === event.currentTarget && event.button === 0) close();
  }}
></div>
<div
  class="focus-view"
  class:shown
  bind:this={panel}
  tabindex="-1"
  role="dialog"
  aria-modal="true"
  aria-label={title}
  data-size={current}
  onkeydown={contain}
  style:left={`${frame.left}px`}
  style:top={`${frame.top}px`}
  style:inline-size={`${frame.width}px`}
  style:block-size={`${frame.height}px`}
>
  <div class="face" bind:this={face}>
    <div
      class="well"
      class:flush
      class:fill={!hug}
      tabindex="-1"
      bind:this={well}
      data-focus-scrolled={scrolled || undefined}
      onscroll={(event) => (scrolled = event.currentTarget.scrollTop > 0)}
    >
      <div class="inner" bind:this={inner}>{@render children()}</div>
    </div>
    <div class="controls">
      <button
        type="button"
        class="control"
        aria-label={large ? m.focus_view_smaller() : m.focus_view_bigger()}
        aria-keyshortcuts={`${IS_MAC ? "Meta" : "Control"}+${large ? "-" : "="}`}
        title={large
          ? m.focus_view_smaller_hint({ keys: sizeKeys })
          : m.focus_view_bigger_hint({ keys: sizeKeys })}
        onclick={() => resize(large ? "regular" : "large")}
      >
        <Icon icon={large ? ArrowShrink02Icon : ArrowExpand01Icon} size={14} />
      </button>
      <button
        type="button"
        class="control"
        aria-label={m.focus_view_close()}
        aria-keyshortcuts="Escape"
        title={m.focus_view_close_hint()}
        onclick={close}
      >
        <Icon icon={Cancel01Icon} size={14} />
      </button>
    </div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    z-index: 25;
    border-radius: var(--content-radius);
    background: var(--scrim);
    visibility: hidden;
    pointer-events: auto;
  }

  .focus-view {
    position: fixed;
    z-index: 26;
    display: flex;
    box-sizing: border-box;
    border-radius: var(--radius-panel);
    background: var(--color-surface);
    box-shadow: var(--shadow-panel);
    color: var(--color-text);
    transform-origin: top left;
    overflow: hidden;
    visibility: hidden;
    pointer-events: auto;
  }

  /* Named only while drawn, so one snapshot never holds a name twice. */
  .scrim.shown {
    visibility: visible;
    view-transition-name: focus-view-scrim;
  }

  .focus-view.shown {
    visibility: visible;
    view-transition-name: focus-view;
  }

  .face {
    --focus-controls: 68px;

    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
  }

  /* Level with a header's mark, above the header as it sticks. */
  .controls {
    position: absolute;
    inset-block-start: 24px;
    inset-inline-end: 24px;
    z-index: 4;
    display: flex;
    gap: 4px;
  }

  .control {
    display: grid;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-control);
    color: var(--color-muted);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .control:hover {
    background: var(--color-control-hover);
    color: var(--color-text);
  }

  .control:active {
    background: var(--color-control-pressed);
  }

  .control:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  /* One scroll well for every kind; a FocusHeader sticks at its top. */
  .well {
    --focus-pad: 24px;

    flex: 1;
    min-block-size: 0;
    padding: var(--focus-pad);
    overflow: auto;
    overscroll-behavior: contain;
    outline: none;
  }

  .well.flush {
    --focus-pad: 0px;
  }

  .flush.fill > .inner {
    block-size: 100%;
  }

  @media (forced-colors: active) {
    .focus-view {
      border: 1px solid CanvasText;
    }
  }

  /* The morph: one frame travels from the source's rect to the view's; the
     source's face is gone by the first third, the view's arrives over the rest. */
  :global(html.focus-morph::view-transition-group(focus-view)),
  :global(html.focus-return::view-transition-group(focus-view)),
  :global(html.focus-resize::view-transition-group(focus-view)) {
    border-radius: var(--radius-panel);
    background: var(--color-surface);
    box-shadow: var(--shadow-panel);
  }

  :global(html.focus-morph::view-transition-group(*)) {
    animation-duration: var(--motion-slow);
    animation-timing-function: var(--ease-emphasized);
  }

  :global(html.focus-return::view-transition-group(*)) {
    animation-duration: var(--motion-base);
    animation-timing-function: var(--ease-exit);
  }

  :global(html.focus-resize::view-transition-group(*)) {
    animation-duration: var(--motion-base);
    animation-timing-function: var(--ease-emphasized);
  }

  :global(html.focus-morph::view-transition-old(root)),
  :global(html.focus-morph::view-transition-new(root)),
  :global(html.focus-return::view-transition-old(root)),
  :global(html.focus-return::view-transition-new(root)),
  :global(html.focus-resize::view-transition-old(root)),
  :global(html.focus-resize::view-transition-new(root)) {
    animation: none;
  }

  :global(html.focus-morph::view-transition-old(focus-view)),
  :global(html.focus-morph::view-transition-new(focus-view)),
  :global(html.focus-return::view-transition-old(focus-view)),
  :global(html.focus-return::view-transition-new(focus-view)),
  :global(html.focus-resize::view-transition-old(focus-view)),
  :global(html.focus-resize::view-transition-new(focus-view)) {
    block-size: 100%;
    object-fit: cover;
    object-position: top left;
    mix-blend-mode: normal;
  }

  :global(html.focus-morph::view-transition-old(focus-view)) {
    animation: focus-view-out calc(var(--motion-slow) / 3) linear both;
  }

  :global(html.focus-morph::view-transition-new(focus-view)) {
    animation: focus-view-in calc(var(--motion-slow) * 2 / 3) linear calc(var(--motion-slow) / 3)
      both;
  }

  :global(html.focus-return::view-transition-old(focus-view)) {
    animation: focus-view-out calc(var(--motion-base) / 3) linear both;
  }

  :global(html.focus-return::view-transition-new(focus-view)) {
    animation: focus-view-in calc(var(--motion-base) * 2 / 3) linear calc(var(--motion-base) / 3)
      both;
  }

  :global(html.focus-resize::view-transition-old(focus-view)) {
    animation: focus-view-out var(--motion-base) var(--ease-out) both;
  }

  :global(html.focus-resize::view-transition-new(focus-view)) {
    animation: focus-view-in var(--motion-base) var(--ease-out) both;
  }

  /* stylelint-disable-next-line keyframes-name-pattern -- Svelte's global prefix. */
  @keyframes -global-focus-view-out {
    to {
      opacity: 0;
    }
  }

  /* stylelint-disable-next-line keyframes-name-pattern -- Svelte's global prefix. */
  @keyframes -global-focus-view-in {
    from {
      opacity: 0;
    }
  }
</style>
