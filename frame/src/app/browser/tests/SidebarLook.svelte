<script lang="ts">
  import "$styles/global.css";
  import { tabFixture } from "$shared/testing/fixtures";
  import type { SidebarNodeView } from "$shared/ipc/bindings";
  import { EssentialTile, EssentialsRail } from "$features/essentials";
  import { SidebarBody, TabList, TabRail, sidebarTree } from "$features/tabs";
  import { Dock, ProfileMenu, ToolStrip } from "$features/dock";
  import * as m from "$shared/i18n/messages";

  let { compact = false }: { compact?: boolean } = $props();

  const open = [
    "rust programming language at DuckDuckGo",
    "Raycast - Your shortcut to everything",
    "X. It's what's happening / X",
    "Agentic Infrastructure - Vercel",
    "New Tab",
  ].map((title, index) => tabFixture({ id: `t${index}`, title }));
  // The first has no page open, as a kept site is until it is visited.
  const kept = ["YouTube", "Spotify", "X"].map((title, index) =>
    tabFixture({
      id: `s${index}`,
      title,
      availability: index === 0 ? { state: "sleeping" } : null,
    }),
  );
  const node = (id: string, section: "favorites" | "today"): SidebarNodeView => ({
    id,
    parent_id: null,
    section,
    kind: { type: "tab", tab_id: id },
  });
  const tree = sidebarTree(
    [...kept.map((tab) => node(tab.id, "favorites")), ...open.map((tab) => node(tab.id, "today"))],
    [...kept, ...open],
  );
  const noop = () => {};
</script>

<div class={["browser-sidebar", "column", compact && "column-rail"]}>
  <div class="sidebar-columns">
    <div class="sidebar-browser-column look-row">
      <div class="look-toolbar">
        <ToolStrip />
        {#if compact}<TabRail entries={open} onSelect={noop} spaces={false} />
          <Dock compact>
            {#snippet sites()}<EssentialsRail
                entries={kept.slice(0, 2)}
                onSelect={noop}
              />{/snippet}
          </Dock>{:else}<span class="look-gap"></span>{/if}
        <ProfileMenu />
      </div>
      {#if !compact}<div class="look-side">
          <SidebarBody pinned={tree.pinned} today={tree.today} splitting={false} onSelect={noop} />
          <Dock>
            {#snippet sites()}
              <TabList
                entries={tree.favorites}
                section="favorites"
                variant="essentials"
                label={m.essentials()}
                splitting={false}
                onSelect={noop}
                >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
              >
            {/snippet}
          </Dock>
        </div>{/if}
    </div>
  </div>
</div>

<style>
  .column {
    display: flex;
    flex-direction: column;
    width: 296px;
    height: 640px;
    padding-block-start: 12px;
    background: var(--color-chrome);
  }

  .column-rail {
    width: 56px;
  }

  .look-row {
    display: flex;
    flex: 1;
    gap: 8px;
    min-height: 0;
  }

  .look-toolbar {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 48px;
    padding-block-end: 8px;
  }

  .look-gap {
    flex: 1;
  }

  .look-side {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
</style>
