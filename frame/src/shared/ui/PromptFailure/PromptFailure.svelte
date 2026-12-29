<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "../Button";

  let {
    id,
    inline = false,
    busy,
    dismiss,
    label = m.action_cancel(),
    retry,
  }: {
    id: string;
    inline?: boolean;
    busy: boolean;
    dismiss: () => void;
    label?: string;
    retry: () => void;
  } = $props();

  let cancel = $state<HTMLButtonElement>();
  let again = $state<HTMLButtonElement>();

  onMount(() => {
    if (!inline) cancel?.focus();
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
<div id={id + "-actions"} class="mt-3 flex flex-wrap justify-end gap-2">
  <Button bind:ref={cancel} disabled={busy} onclick={dismiss}>{label}</Button>
  <Button bind:ref={again} disabled={busy} onclick={retry}>{m.surface_retry()}</Button>
</div>
