<script lang="ts">
  import { untrack } from "svelte";
  import { InboxSession } from "$domain/inbox";
  import { tabs } from "$domain/tabs";
  import { loadInboxTool } from "$features/inbox";
  import { revealTask } from "$features/tasks";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import type { PanelHostProps } from "../tool-views";
  import ToolFrame from "../ToolFrame.svelte";

  let props: PanelHostProps = $props();

  // A private window has no Inbox: nothing is read for it.
  let incognito = $derived(tabs.profile()?.kind === "incognito");

  // The host owns the session so the header's count and the list read one page.
  let session = $state.raw<InboxSession | null>(null);
  $effect(() => {
    const owner = props.profile;
    if (incognito || owner === "unbound") {
      session = null;
      return;
    }
    return untrack(() => {
      const current = new InboxSession(owner);
      session = current;
      void current.start();
      return () => current.dispose();
    });
  });

  let needs = $derived(session?.counts?.needs_you ?? 0);
</script>

<ToolFrame {...props} caption={false} scrolls={false}>
  {#snippet actions()}{#if needs > 0}<span class="needs"
        >{needs === 1 ? m.inbox_count_needs_one() : m.inbox_count_needs({ count: needs })}</span
      >{/if}{/snippet}
  {#if session}{@const current = session}<LazyView
      loader={loadInboxTool}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}
      >{#snippet children(Inbox)}<Inbox
          session={current}
          profile={props.profile}
          onopentask={(task: string) => revealTask(props.profile, task)}
        />{/snippet}</LazyView
    >{:else}<p class="private" role="status" tabindex="-1" data-tool-focus>
      {m.inbox_private()}
    </p>{/if}
</ToolFrame>

<style>
  .needs {
    flex: none;
    margin-inline-end: 4px;
    padding: 2px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-accent-soft);
    color: var(--color-accent);
    font-size: var(--text-label);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .private {
    margin: auto;
    padding: 24px 32px 64px;
    outline: none;
    color: var(--color-muted);
    font-size: var(--text-body);
    text-align: center;
    text-wrap: balance;
  }
</style>
