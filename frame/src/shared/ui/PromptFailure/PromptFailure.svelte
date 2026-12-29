<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "../Button";

  let {
    id,
    inline = false,
    busy,
    failure = null,
    dismiss,
    label = m.action_cancel(),
    retry,
  }: {
    id: string;
    inline?: boolean;
    busy: boolean;
    failure?: string | null;
    dismiss: () => void;
    label?: string;
    retry: () => void;
  } = $props();

  let cancel = $state<HTMLButtonElement>();
  let again = $state<HTMLButtonElement>();

  onMount(() => {
    if (!inline) cancel?.focus();
  });

  // Disabling a focused button can move focus to the document body.
  let restoreFocus = false;
  $effect.pre(() => {
    if (busy) restoreFocus = document.activeElement === cancel || document.activeElement === again;
  });
  $effect(() => {
    if (busy || !restoreFocus) return;
    restoreFocus = false;
    if (document.activeElement === document.body) cancel?.focus();
  });

  function onkeydown(event: KeyboardEvent) {
    if (busy) return;
    if (inline && document.activeElement !== cancel && document.activeElement !== again) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      dismiss();
    } else if (event.key === "Tab" && !inline) {
      event.preventDefault();
      (document.activeElement === cancel ? again : cancel)?.focus();
    }
  }
</script>

<svelte:window {onkeydown} />

<p {id} class="text-[12px] leading-4 text-text">{m.surface_render_failed()}</p>
{#if failure}
  <p role="alert" class="mt-2 text-[11.5px] leading-4 text-danger">{failure}</p>
{/if}
<div id={id + "-actions"} class="mt-3 flex flex-wrap justify-end gap-2">
  <Button bind:ref={cancel} disabled={busy} onclick={dismiss}>{label}</Button>
  <Button bind:ref={again} disabled={busy} onclick={retry}>{m.surface_retry()}</Button>
</div>
