<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { FieldMode } from "../lib/field";

  let {
    mode,
    agentRefusal = null,
    onchange,
    onrefused,
  }: {
    mode: FieldMode;
    /** Why the agent cannot take this request; null once it can. */
    agentRefusal?: string | null;
    onchange: (mode: FieldMode) => void;
    /** The person asked for the agent while it cannot run here. */
    onrefused?: () => void;
  } = $props();

  const id = $props.id();
  const choose = (next: FieldMode) => {
    if (next === "agent" && agentRefusal !== null) onrefused?.();
    else if (next !== mode) onchange(next);
  };
  function key(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    choose(mode === "search" ? "agent" : "search");
  }
</script>

<!-- The field's two kinds of request, on its lower edge. It changes only when
     the person changes it. -->
<div
  class="switch"
  role="radiogroup"
  tabindex="-1"
  aria-label={m.desk_field_mode()}
  data-mode={mode}
  onkeydown={key}
>
  <span class="thumb" aria-hidden="true"></span>
  <button
    type="button"
    role="radio"
    aria-checked={mode === "search"}
    tabindex={mode === "search" ? 0 : -1}
    onclick={() => choose("search")}>{m.desk_field_search()}</button
  >
  <button
    type="button"
    role="radio"
    aria-checked={mode === "agent"}
    aria-disabled={agentRefusal !== null || undefined}
    aria-describedby={agentRefusal !== null ? `${id}-why` : undefined}
    tabindex={mode === "agent" ? 0 : -1}
    onclick={() => choose("agent")}>{m.desk_field_agent()}</button
  >
  {#if agentRefusal !== null}<span id={`${id}-why`} class="sr-only">{agentRefusal}</span>{/if}
</div>

<style>
  .switch {
    position: relative;
    display: inline-grid;
    grid-template-columns: 1fr 1fr;
    padding: 2px;
    border-radius: var(--radius-capsule);
    isolation: isolate;
  }

  .thumb {
    position: absolute;
    z-index: -1;
    inset-block: 2px;
    inset-inline-start: 2px;
    inline-size: calc(50% - 2px);
    border-radius: var(--radius-capsule);
    background: var(--color-fill-hover);
    transition: translate var(--motion-base) var(--ease-snap);
  }

  .switch[data-mode="agent"] .thumb {
    translate: 100% 0;
  }

  .switch[data-mode="agent"]:dir(rtl) .thumb {
    translate: -100% 0;
  }

  button {
    min-inline-size: 64px;
    block-size: 22px;
    padding-inline: 12px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.01em;
    cursor: default;
    transition: color var(--motion-fast) var(--ease-out);
  }

  button[aria-checked="true"] {
    color: var(--color-text);
  }

  button[aria-disabled="true"] {
    color: var(--color-faint);
  }

  button:focus-visible {
    outline-offset: 0;
  }

  button:not([aria-checked="true"], [aria-disabled="true"]):hover {
    color: var(--color-label-secondary);
  }

  @media (prefers-reduced-motion: reduce) {
    .thumb {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .switch .thumb {
    transition: none;
  }

  @media (forced-colors: active) {
    .thumb {
      border: 1px solid CanvasText;
    }
  }
</style>
