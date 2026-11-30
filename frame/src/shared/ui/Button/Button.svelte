<script lang="ts">
  import "../Shine/shine.css";
  import "./control.css";
  import type { Snippet } from "svelte";
  import KeyHint from "../KeyHint/KeyHint.svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  let {
    children,
    variant = "secondary",
    size = "regular",
    shape = "rounded",
    pending = false,
    disabled = false,
    shortcut,
    ref = $bindable(),
    class: className = "",
    ...rest
  }: HTMLButtonAttributes & {
    children: Snippet;
    ref?: HTMLButtonElement;
    /** Primary is the accent fill; secondary is the shine plate; quiet is a
     *  flat fill for a card or a canvas; ghost is bare until hovered; danger
     *  is red; link is text in a sentence. */
    variant?: "primary" | "secondary" | "quiet" | "ghost" | "danger" | "link";
    /** Compact and regular are the one control size. Large is for a page's
     *  single call to action, such as onboarding. */
    size?: "compact" | "regular" | "large";
    /** Capsule applies to large only. */
    shape?: "rounded" | "capsule";
    pending?: boolean;
    /** Keys that do the same, drawn after the label; name them with aria-keyshortcuts. */
    shortcut?: readonly string[];
  } = $props();
  let link = $derived(variant === "link");
</script>

<button
  bind:this={ref}
  type="button"
  {...rest}
  disabled={disabled || pending}
  aria-busy={pending || undefined}
  class={[
    "ui-button",
    !link && "ui-control",
    variant === "secondary" && "ui-shine ui-shine-press",
    className,
  ]}
  data-variant={variant}
  data-size={size === "large" ? "large" : "regular"}
  data-shape={shape}
>
  {#if pending}<span class="pending" aria-hidden="true"><i></i><i></i><i></i></span>{/if}
  {@render children()}
  {#if shortcut?.length}<span class="shortcut" aria-hidden="true"
      ><KeyHint keys={[...shortcut]} tone="inherit" /></span
    >{/if}
</button>

<style>
  .ui-button {
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-fast) var(--ease-smooth),
      opacity var(--motion-fast) var(--ease-smooth);
  }

  .ui-button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .ui-button:disabled {
    opacity: 0.5;
  }

  .ui-button:active:not(:disabled) {
    scale: 0.97;
    transition-duration: var(--motion-fast);
  }

  /* Primary is the lit rung, solid: the brightest thing on the row. */
  .ui-button[data-variant="primary"] {
    background: var(--color-lit);
    color: var(--color-on-lit);
  }

  .ui-button[data-variant="primary"]:hover:not(:disabled) {
    background: var(--color-lit-hover);
  }

  .ui-button[data-variant="primary"]:active:not(:disabled) {
    background: var(--color-lit);
  }

  .ui-button[data-variant="quiet"] {
    background: var(--color-fill);
    color: var(--color-text);
  }

  .ui-button[data-variant="quiet"]:hover:not(:disabled) {
    background: var(--color-fill-hover);
  }

  .ui-button[data-variant="quiet"]:active:not(:disabled) {
    background: var(--color-fill-pressed);
  }

  .ui-button[data-variant="ghost"] {
    background: transparent;
    color: var(--color-muted);
  }

  .ui-button[data-variant="ghost"]:hover:not(:disabled) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .ui-button[data-variant="ghost"]:active:not(:disabled) {
    background: var(--color-fill-pressed);
  }

  .ui-button[data-variant="danger"] {
    background: color-mix(in srgb, var(--color-danger) 14%, transparent);
    color: var(--color-danger);
  }

  .ui-button[data-variant="danger"]:hover:not(:disabled) {
    background: color-mix(in srgb, var(--color-danger) 18%, transparent);
  }

  .ui-button[data-variant="danger"]:active:not(:disabled) {
    background: color-mix(in srgb, var(--color-danger) 24%, transparent);
  }

  /* Text in a sentence: it takes the sentence's type and only the underline says it acts. */
  .ui-button[data-variant="link"] {
    display: inline;
    padding: 0;
    border: 0;
    border-radius: 2px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: inherit;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentcolor 40%, transparent);
    text-underline-offset: 2px;
    cursor: default;
  }

  .ui-button[data-variant="link"]:hover:not(:disabled) {
    text-decoration-color: currentcolor;
  }

  .ui-button[data-variant="link"]:active:not(:disabled) {
    scale: 1;
  }

  .shortcut {
    display: inline-flex;
    margin-inline-end: -4px;
  }

  .ui-button[data-size="large"] {
    min-height: var(--control-large);
    padding-inline: 16px;
    border-radius: var(--radius-control-large);
    font-size: var(--text-body);
  }

  .ui-button[data-size="large"][data-shape="capsule"] {
    border-radius: var(--radius-capsule);
    padding-inline: 18px;
  }

  .pending {
    display: inline-flex;
    gap: 3px;
  }

  .pending > i {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: currentcolor;
    animation: pending 900ms var(--ease-in-out) infinite;
  }

  .pending > i:nth-child(2) {
    animation-delay: 150ms;
  }

  .pending > i:nth-child(3) {
    animation-delay: 300ms;
  }

  @keyframes pending {
    0%,
    100% {
      opacity: 0.25;
    }

    50% {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ui-button:active:not(:disabled) {
      scale: 1;
    }
  }

  @media (forced-colors: active) {
    .ui-button[data-variant="primary"] {
      background: Highlight;
      color: HighlightText;
    }
  }
</style>
