<script lang="ts">
  import { SidebarBody, SpaceBar, sidebarTree } from "$features/tabs";
  import { SystemRows } from "$features/sidebar";
  import { tabs } from "$domain/tabs";

  const tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.tabs()));
</script>

<!-- The left side as Shell composes it: the area in the head's row, Tasks and
     Automations over the desks, each desk with its pages, loose pages last. -->
<aside
  class="browser-sidebar"
  style="display: flex; flex-direction: column; box-sizing: border-box; inline-size: 260px; block-size: 100%; padding: 10px 8px; background: var(--color-chrome)"
>
  <div style="display: flex; align-items: center; padding-inline: 8px 6px; block-size: 36px">
    <SpaceBar inline />
  </div>
  <SidebarBody
    pinned={tree.pinned}
    today={tree.today}
    splitting={false}
    onSelect={() => {}}
    system
    areaInHead
  >
    {#snippet lead()}<SystemRows
        ontasks={() => {}}
        onautomations={() => {}}
        current={null}
      />{/snippet}
  </SidebarBody>
</aside>
