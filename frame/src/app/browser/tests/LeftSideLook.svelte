<script lang="ts">
  import { SidebarBody, SpaceBar, sidebarTree } from "$features/tabs";
  import { tabs } from "$domain/tabs";

  const tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.tabs()));
</script>

<!-- The left side as Shell composes it: each desk with its pages as a tree, loose pages, the area at the foot. -->
<aside
  class="browser-sidebar"
  style="display: flex; flex-direction: column; box-sizing: border-box; inline-size: 260px; block-size: 100%; padding: 10px 8px; background: var(--color-chrome)"
>
  <SidebarBody
    pinned={tree.pinned}
    today={tree.today}
    splitting={false}
    onSelect={() => {}}
    system
    spaceAtFoot
  />
  <SpaceBar foot />
</aside>
