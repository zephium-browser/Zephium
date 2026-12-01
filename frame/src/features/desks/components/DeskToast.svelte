<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import { deskToast } from "$session/desk-toast.svelte";

  /** Floating stands it at the foot of the main view, for a column folded to its rail. */
  let { floating = false }: { floating?: boolean } = $props();
  const toast = $derived(deskToast.current);
</script>

{#if toast}{#key toast.serial}<div
      class="toast"
      data-floating={floating || undefined}
      role="status"
    >
      <p dir="auto">{toast.text}</p>
      {#if toast.undo}<Button variant="quiet" size="compact" onclick={() => void deskToast.undo()}
          >{m.desks_undo()}</Button
        >{/if}
      <IconButton
        icon={Cancel01Icon}
        size={11}
        buttonSize={22}
        shape="circle"
        label={m.desks_dismiss()}
        onclick={() => deskToast.dismiss()}
      />
    </div>{/key}{/if}

<style>
  .toast {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 8px 8px;
    padding-block: 5px;
    padding-inline: 12px 5px;
    border-radius: var(--radius-control-large);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    font-size: var(--text-label);
    animation: toast-in var(--motion-base) var(--ease-emphasized);
  }

  .toast[data-floating] {
    position: fixed;
    z-index: 40;
    inset-block-end: 20px;
    inset-inline-start: 50%;
    max-inline-size: min(420px, calc(100vw - 32px));
    margin: 0;
    translate: -50% 0;
  }

  .toast[data-floating]:dir(rtl) {
    translate: 50% 0;
  }

  p {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }
</style>
