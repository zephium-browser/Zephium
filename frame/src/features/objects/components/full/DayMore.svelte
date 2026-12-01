<script lang="ts">
  import type { Snippet } from "svelte";
  import "$shared/ui/Menu/popover.css";

  let {
    count,
    label,
    day,
    children,
  }: { count: string; label: string; day: string; children: Snippet } = $props();

  const GAP = 6;
  const EDGE = 12;
  const id = $props.id();
  let trigger: HTMLButtonElement;
  let panel: HTMLDivElement;
  let open = $state(false);

  function place() {
    const anchor = trigger.getBoundingClientRect();
    const rtl = getComputedStyle(trigger).direction === "rtl";
    const { clientWidth: width, clientHeight: height } = document.documentElement;
    const left = rtl ? anchor.right - panel.offsetWidth : anchor.left;
    const below = height - anchor.bottom - GAP - EDGE;
    const above = anchor.top - GAP - EDGE;
    panel.style.maxHeight = "";
    const flipped = panel.offsetHeight > below && above > below;
    panel.style.left = `${Math.max(EDGE, Math.min(left, width - panel.offsetWidth - EDGE))}px`;
    panel.style.maxHeight = `${Math.max(0, flipped ? above : below)}px`;
    panel.style.top = flipped ? "auto" : `${Math.max(EDGE, anchor.bottom + GAP)}px`;
    panel.style.bottom = flipped ? `${Math.max(EDGE, height - anchor.top + GAP)}px` : "auto";
    panel.style.transformOrigin = `${rtl ? "right" : "left"} ${flipped ? "bottom" : "top"}`;
  }

  const controls = () =>
    Array.from(
      panel.querySelectorAll<HTMLButtonElement | HTMLInputElement>(
        "button:not(:disabled), input:not(:disabled)",
      ),
    );

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.stopPropagation();
      event.preventDefault();
      panel.hidePopover();
      trigger.focus({ preventScroll: true });
      return;
    }
    if (event.key !== "Tab") return;
    const items = controls();
    const at = items.findIndex((item) => item === document.activeElement);
    const end = event.shiftKey ? 0 : items.length - 1;
    if (at !== -1 && at !== end) return;
    event.preventDefault();
    (items[event.shiftKey ? items.length - 1 : 0] ?? panel).focus();
  }

  $effect(() => {
    if (!open) return;
    const away = () => panel.hidePopover();
    window.addEventListener("blur", away);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("blur", away);
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  });
</script>

<button
  bind:this={trigger}
  type="button"
  class="more nodrag nopan"
  aria-label={label}
  aria-haspopup="dialog"
  aria-expanded={open}
  aria-controls={id}
  popovertarget={id}>{count}</button
>
<div
  bind:this={panel}
  {id}
  popover="auto"
  role="dialog"
  aria-label={day}
  tabindex="-1"
  class="ui-menu ui-popover day-more nodrag nopan nowheel"
  data-menu-material="opaque"
  {onkeydown}
  onbeforetoggle={(event) => {
    if (event.newState === "open") trigger.focus({ preventScroll: true });
  }}
  ontoggle={(event) => {
    open = event.newState === "open";
    if (open) {
      place();
      (controls()[0] ?? panel).focus({ preventScroll: true });
    }
  }}
>
  {@render children()}
</div>

<style>
  .day-more {
    position: fixed;
    inset: auto;
    margin: 0;
    border: 0;
    max-inline-size: calc(100vw - 24px);
  }

  .day-more:not(:popover-open) {
    display: none;
  }

  @media (forced-colors: active) {
    .day-more {
      border: 1px solid ButtonText;
    }
  }
</style>
