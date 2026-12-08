<script lang="ts">
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon from "../Icon/Icon.svelte";
  import Tooltip from "../Tooltip/Tooltip.svelte";
  import type { TooltipSide } from "../Tooltip/context";

  let {
    icon,
    label,
    size = 16,
    buttonSize = 28,
    variant = "ghost",
    active = false,
    disabled = false,
    haspopup = false,
    expanded,
    controls,
    class: className = "",
    onclick,
    onmenu,
    pending = false,
    shape = "rounded",
    shortcut,
    title,
    tooltipSide,
    mark,
    text,
    onpointerdown,
    onpointermove,
    onpointerup,
    onpointercancel,
    oncontextmenu,
    ...rest
  }: Omit<HTMLButtonAttributes, "onclick" | "class" | "title" | "children"> & {
    /** Its name written beside the icon, for a control that reads better named. */
    text?: string;
    shape?: "rounded" | "circle";
    /** Solid is the one filled action at the end of a composer, such as Send. */
    variant?: "ghost" | "glass" | "solid";
    label: string;
    size?: number;
    buttonSize?: number;
    active?: boolean;
    disabled?: boolean;
    pending?: boolean;
    haspopup?: boolean | "menu" | "dialog";
    expanded?: boolean;
    controls?: string;
    class?: string;
    onclick?: (event: MouseEvent) => void;
    /** Opens a menu for the button: on a right click, the context-menu key,
     *  or a press held in place. The click that ends a held press is not a
     *  click. Gets the button's box, for a menu to hang from. */
    onmenu?: (anchor: DOMRect) => void;
    /** The key that does the same, said in the tooltip after the label. */
    shortcut?: string | string[];
    /** Says more than the label in the tooltip, where the name alone is not enough. */
    title?: string;
    /** Where the tooltip opens: beside a vertical column, below a row. */
    tooltipSide?: TooltipSide;
  } & (
      | { icon: IconSvgElement; mark?: never }
      | {
          icon?: never;
          /** A mark of its own drawn in place of the icon, such as an agent's. */
          mark: Snippet;
        }
    ) = $props();

  const HOLD_MS = 450;
  const SLOP = 6;
  let hold: ReturnType<typeof setTimeout> | undefined;
  let held = false;
  let origin = { x: 0, y: 0 };

  type Pointer = PointerEvent & { currentTarget: EventTarget & HTMLButtonElement };
  type Mouse = MouseEvent & { currentTarget: EventTarget & HTMLButtonElement };

  // A trigger's own handlers, such as a menu's, come in through the props and
  // run before the button's.
  function press(event: Pointer) {
    onpointerdown?.(event);
    // A held press may have opened a menu that swallowed its release, so the
    // next press is what says the last one is over.
    held = false;
    clearTimeout(hold);
    if (!onmenu || event.button !== 0) return;
    origin = { x: event.clientX, y: event.clientY };
    const button = event.currentTarget as HTMLElement;
    hold = setTimeout(() => {
      held = true;
      onmenu(button.getBoundingClientRect());
    }, HOLD_MS);
  }

  function drift(event: Pointer) {
    onpointermove?.(event);
    if (Math.hypot(event.clientX - origin.x, event.clientY - origin.y) > SLOP) clearTimeout(hold);
  }

  function release(event: Pointer) {
    (event.type === "pointerup" ? onpointerup : onpointercancel)?.(event);
    clearTimeout(hold);
  }

  function menu(event: Mouse) {
    oncontextmenu?.(event);
    if (!onmenu) return;
    event.preventDefault();
    clearTimeout(hold);
    onmenu((event.currentTarget as HTMLElement).getBoundingClientRect());
  }

  function click(event: MouseEvent) {
    if (held) {
      held = false;
      return;
    }
    onclick?.(event);
  }
</script>

<Tooltip
  label={text && title === undefined && !shortcut ? "" : (title ?? label)}
  {shortcut}
  side={tooltipSide}
  describes={title !== undefined && title !== label}
  disabled={disabled || pending}
  {...rest}
  onclick={click}
  onpointerdown={press}
  onpointermove={drift}
  onpointerup={release}
  onpointercancel={release}
  oncontextmenu={menu}
>
  {#snippet child({ props })}
    <!-- What a trigger's own props say about its popup stands over these. -->
    <button
      aria-haspopup={haspopup === true ? "menu" : haspopup || undefined}
      aria-expanded={expanded}
      aria-controls={controls}
      {...props}
      type="button"
      data-shape={shape}
      data-variant={variant}
      aria-label={label}
      aria-pressed={active || undefined}
      aria-busy={pending || undefined}
      data-named={text ? "" : undefined}
      class={["icon-button", active && "icon-button-active", className]}
      style:--icon-button-size={`${buttonSize}px`}
    >
      {#if mark}{@render mark()}{:else if icon}<Icon {icon} {size} />{/if}
      {#if text}<span class="text">{text}</span>{/if}
    </button>
  {/snippet}
</Tooltip>

<style>
  /* Named: the icon and its word, as wide as they are. */
  .icon-button[data-named] {
    gap: 6px;
    width: auto;
    padding-inline: 10px 12px;
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
  }

  .text {
    white-space: nowrap;
  }

  /* The menu or panel it opens is up: it stays lit until that closes. */
  .icon-button[data-state="open"][data-variant="ghost"] {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  /* The raised sibling of the flat chrome button: same footprint, the shared
     control fill on top, and the same plate as every other active thing when
     it is the one that is on. */
  .icon-button[data-variant="glass"] {
    border-radius: var(--radius-control);
    background: var(--color-control);
    color: var(--color-on-control);
    box-shadow: var(--shadow-control);
    transition:
      background-color var(--motion-ui-fast) var(--ease-ui),
      color var(--motion-ui-fast) var(--ease-ui),
      box-shadow var(--motion-ui-fast) var(--ease-ui),
      scale var(--motion-ui-normal) var(--ease-ui);
  }

  .icon-button[data-variant="glass"][data-shape="circle"] {
    border-radius: var(--radius-capsule);
  }

  .icon-button[data-variant="glass"]:hover:not(:disabled) {
    background: var(--color-control-hover);
    color: var(--color-on-control-strong);
  }

  .icon-button[data-variant="glass"]:active:not(:disabled) {
    background: var(--color-control-pressed);
    transform: none;
    scale: 0.96;
    transition-duration: var(--motion-ui-fast);
  }

  .icon-button[data-variant="glass"].icon-button-active {
    background: var(--row-active);
    box-shadow: var(--row-rim);
    color: var(--color-text);
  }

  .icon-button[data-variant="solid"] {
    background: var(--color-text);
    color: var(--color-page);
  }

  .icon-button[data-variant="solid"]:disabled,
  .icon-button[data-variant="solid"]:disabled:hover {
    background: var(--color-text);
    color: var(--color-page);
    opacity: 0.22;
  }

  .icon-button[data-variant="solid"]:hover:not(:disabled) {
    background: color-mix(in oklab, var(--color-text) 86%, var(--color-page));
    color: var(--color-page);
  }

  @media (forced-colors: active) {
    .icon-button[data-variant="glass"] {
      border: 1px solid ButtonText;
      box-shadow: none;
    }
  }
</style>
