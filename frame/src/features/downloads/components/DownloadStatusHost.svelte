<script lang="ts">
  import { untrack } from "svelte";
  import { DownloadSession, finished } from "$domain/downloads";
  import * as attention from "$session/attention.svelte";
  import * as m from "$shared/i18n/messages";
  import LazyView from "$shared/ui/LazyView";

  let { profile, onopen }: { profile: string; onopen: () => void } = $props();
  const loadCard = () => import("./DownloadStatus.svelte");
  let session = $state.raw(untrack(() => new DownloadSession(profile)));
  let active = $derived(session.entries.filter((entry) => !finished(entry)));
  let announced: ReadonlySet<string> | null = null;

  $effect(() => {
    const next = new DownloadSession(profile);
    session = next;
    announced = null;
    // Read one bounded native snapshot, then listen without idle polling.
    void next.start(false);
    return () => next.stop();
  });

  // Raise the sidebar as soon as a transfer starts or needs a decision,
  // even if the first card is still loading.
  $effect(() => {
    const starting = active.some(
      (entry) =>
        !announced?.has(entry.id) && (entry.state === "pending" || entry.state === "receiving"),
    );
    announced = new Set(active.map((entry) => entry.id));
    if (starting) attention.pulse(3500);
    if (active.some((entry) => entry.state === "held")) return attention.hold();
  });
</script>

{#if session.entries.length}
  {#key session}
    <LazyView
      loader={loadCard}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
    >
      {#snippet children(Card)}<Card {session} {active} {onopen} />{/snippet}
    </LazyView>
  {/key}
{/if}
