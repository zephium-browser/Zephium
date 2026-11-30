<script lang="ts">
  import { tick, untrack } from "svelte";
  import { InboxSession } from "$domain/inbox";
  import { tabs } from "$domain/tabs";
  import { listItems, loadMakeTasksSheet } from "$features/capture";
  import { loadInboxTool } from "$features/inbox";
  import type { MakeTasksSource, SpaceId } from "$shared/ipc/bindings";
  import { revealTask } from "$features/tasks";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import type { PanelHostProps } from "../tool-views";
  import ToolFrame from "../ToolFrame.svelte";

  let props: PanelHostProps = $props();

  // A private window has no Inbox: nothing is read for it.
  let incognito = $derived(tabs.profile()?.kind === "incognito");

  // The host owns the session, so it outlives the lazily loaded list.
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

  // "Make these tasks" opens over the list; the list keeps its place behind it.
  let making = $state.raw<{
    titles: string[];
    source: MakeTasksSource;
    home: { area: SpaceId | null; project: null };
  } | null>(null);
  let opener: HTMLElement | null = null;
  async function close() {
    making = null;
    const back = opener;
    opener = null;
    await tick();
    back?.focus({ preventScroll: true });
  }
</script>

<ToolFrame {...props} caption={false} scrolls={false}>
  {#if session}{@const current = session}
    <div class="stack">
      <div class="host" inert={making !== null}>
        <LazyView
          loader={loadInboxTool}
          loadingLabel={m.panel_loading()}
          failureLabel={m.panel_load_failed()}
          retryLabel={m.panel_retry()}
          >{#snippet children(Inbox)}<Inbox
              session={current}
              profile={props.profile}
              onopentask={(task: string) => revealTask(props.profile, task)}
              onmaketasks={(request) => {
                opener =
                  document.activeElement instanceof HTMLElement ? document.activeElement : null;
                making = {
                  titles: listItems(request.text),
                  source: request.source,
                  home: request.home,
                };
              }}
            />{/snippet}</LazyView
        >
      </div>
      {#if making}{@const sheet = making}
        <div class="making">
          <LazyView
            loader={loadMakeTasksSheet}
            loadingLabel={m.panel_loading()}
            failureLabel={m.panel_load_failed()}
            retryLabel={m.panel_retry()}
            >{#snippet children(Sheet)}<Sheet
                profile={props.profile}
                titles={sheet.titles}
                source={sheet.source}
                home={sheet.home}
                onclose={close}
                ondone={close}
              />{/snippet}</LazyView
          >
        </div>{/if}
    </div>{:else}<p class="private" role="status" tabindex="-1" data-tool-focus>
      {m.inbox_private()}
    </p>{/if}
</ToolFrame>

<style>
  .stack {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
  }

  .host {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
  }

  .making {
    position: absolute;
    z-index: 2;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 16px;
    background: var(--scrim);
    animation: making-in var(--motion-fast) var(--ease-out);
  }

  @keyframes making-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .making {
      animation: none;
    }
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
