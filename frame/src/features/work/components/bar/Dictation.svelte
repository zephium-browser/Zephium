<script module lang="ts">
  const loadVoice = () => import("./VoiceView.svelte");
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import Button from "$shared/ui/Button";
  import LazyView from "$shared/ui/LazyView";

  let {
    oncommit,
    onclose,
  }: {
    oncommit: (text: string) => void;
    onclose: () => void;
  } = $props();

  let toggleTake = $state<() => void>();

  export function toggle() {
    if (toggleTake) toggleTake();
    else onclose();
  }
</script>

<svelte:window
  onkeydowncapture={(event) => {
    if (event.key !== "Escape" || event.defaultPrevented || isComposing(event)) return;
    // The panel handles Escape on the way back up. Unmounting also disposes a live take.
    event.preventDefault();
    onclose();
  }}
/>

<LazyView
  loader={loadVoice}
  loadingLabel={m.surface_loading()}
  failureLabel={m.voice_problem_unavailable()}
  retryLabel={m.voice_remedy_retry()}
>
  {#snippet children(Voice)}
    <Voice bind:toggleTake {oncommit} {onclose} />
  {/snippet}
</LazyView>
{#if !toggleTake}
  <Button size="compact" onclick={onclose}>{m.voice_cancel()}</Button>
{/if}
