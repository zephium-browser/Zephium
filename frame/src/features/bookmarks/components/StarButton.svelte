<script lang="ts">
  import { StarIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { bookmarksChrome } from "../lib/chrome.svelte";
  import { bookmarkSave } from "../lib/save.svelte";

  let active = $derived(tabs.activeTab());
  let eligible = $derived(
    browserPage.currentPage() === null &&
      tabs.profile()?.kind !== "incognito" &&
      active !== undefined &&
      (active.content ?? "web") === "web" &&
      !!active.url &&
      /^https?:\/\//iu.test(active.url),
  );
  let url = $derived(eligible ? (active?.url ?? null) : null);
  let saved = $derived(
    url !== null && bookmarksChrome.current !== null && bookmarksChrome.current.url === url,
  );

  $effect(() => {
    void bookmarksChrome.lookup(url);
  });

  function toggle(event: MouseEvent) {
    if (!eligible || !url) return;
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const current = bookmarksChrome.current;
    if (current && current.url === url) bookmarkSave.openItem(rect, current);
    else void bookmarkSave.openPage(rect, { url, title: active?.title || url });
  }
</script>

<IconButton
  icon={StarIcon}
  class="bookmark-star"
  label={saved ? m.bookmark_saved() : m.bookmark_add()}
  buttonSize={26}
  size={15}
  active={saved}
  disabled={!eligible}
  onclick={toggle}
/>

<style>
  :global(.bookmark-star[aria-pressed="true"]) {
    color: var(--color-accent);
  }

  :global(.bookmark-star[aria-pressed="true"] svg) {
    fill: currentcolor;
  }
</style>
