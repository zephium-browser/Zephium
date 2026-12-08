<script lang="ts">
  import {
    Add01Icon,
    BookmarkAdd02Icon,
    FolderAddIcon,
    Link01Icon,
  } from "@hugeicons/core-free-icons";
  import type { ToolHostProps } from "$session/tool-drafts.svelte";
  import { commands } from "$shared/ipc/bindings";
  import { keymap } from "$domain/keymap";
  import { IS_MAC } from "$shared/platform";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import LazyView from "$shared/ui/LazyView";
  import type { PanelAction } from "$shared/ui/PanelHeader";
  import { bookmarkCompose, loadBookmarksPanel } from "$features/bookmarks";
  import ToolFrame from "../ToolFrame.svelte";
  import * as m from "$shared/i18n/messages";
  let props: ToolHostProps = $props();

  const keys = $derived.by(() => {
    const accelerator = keymap.all().find((entry) => entry.id === "bookmark.add")?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
  });

  // One Add, three kinds of thing to add.
  const add = $derived<PanelAction>({
    icon: Add01Icon,
    label: m.bookmarks_menu(),
    menu: {
      entries: [
        {
          kind: "item",
          id: "page",
          label: m.bookmarks_add_page(),
          icon: BookmarkAdd02Icon,
          hint: keys,
        },
        { kind: "item", id: "link", label: m.bookmarks_add_link(), icon: Link01Icon },
        { kind: "item", id: "folder", label: m.bookmarks_menu_new_folder(), icon: FolderAddIcon },
      ],
      onselect: (id) => {
        if (id === "page") void commands.runCommand("bookmark.add").catch(() => {});
        else bookmarkCompose.request(id === "link" ? "link" : "folder");
      },
    },
  });
</script>

<ToolFrame
  {...props}
  caption={false}
  primary={add}
  searchLabel={m.bookmarks_search()}
  scrolls={false}
>
  <LazyView
    loader={loadBookmarksPanel}
    loadingLabel={m.panel_loading()}
    failureLabel={m.panel_load_failed()}
    retryLabel={m.panel_retry()}
    >{#snippet children(Panel)}<Panel
        profile={props.profile}
        query={props.state.query}
      />{/snippet}</LazyView
  >
</ToolFrame>
