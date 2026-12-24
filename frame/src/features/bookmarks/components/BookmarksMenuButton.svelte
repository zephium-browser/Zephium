<script lang="ts">
  import { Bookmark02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";
  import { bookmarksMenu } from "../lib/menu.svelte";

  let { compact = false }: { compact?: boolean } = $props();
</script>

<IconButton
  icon={Bookmark02Icon}
  class="bookmarks-menu-trigger"
  label={m.bookmarks_menu_label()}
  buttonSize={compact ? 26 : 28}
  size={16}
  active={bookmarksMenu.open}
  onclick={(event) => bookmarksMenu.toggle(event.currentTarget as HTMLElement)}
/>
