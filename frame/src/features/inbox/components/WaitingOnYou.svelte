<script lang="ts">
  import { untrack } from "svelte";
  import { InboxSession } from "$domain/inbox";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";

  let { profile, onopentask }: { profile: string; onopentask: (task: string) => void } = $props();

  // The Inbox's decisions, read for as long as the Tasks page stands; the list
  // is the Inbox's own, loaded as the tool loads it.
  const loadInbox = () => import("./InboxTool.svelte");
  let session = $state.raw<InboxSession | null>(null);
  $effect(() => {
    const owner = profile;
    return untrack(() => {
      const current = new InboxSession(owner);
      session = current;
      void current.start();
      return () => current.dispose();
    });
  });
</script>

{#if session}{@const current = session}{#key current}<LazyView
      loader={loadInbox}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}
      >{#snippet children(Inbox)}<Inbox
          session={current}
          {profile}
          {onopentask}
          embedded
        />{/snippet}</LazyView
    >{/key}{/if}
