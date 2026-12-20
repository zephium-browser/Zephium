<script lang="ts">
  import LazyView from "$shared/ui/LazyView";
  import { tick, onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import { surface as browser } from "$domain/surface";
  import {
    EXTENSIONS_TARGET,
    sections,
    searchSettings,
    shownSections,
    type SettingsSection,
  } from "../lib/settings-model";
  import * as state from "../lib/settings-state.svelte";
  import NewTabPage from "./sections/NewTabPage.svelte";
  import Icon from "$shared/ui/Icon";
  import { ArrowRight01Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import EmptyState from "$shared/ui/EmptyState";
  import Button from "$shared/ui/Button";
  const loaders = {
    appearance: () => import("./sections/AppearancePage.svelte"),
    general: () => import("./sections/GeneralPage.svelte"),
    tabs: () => import("./sections/TabsPage.svelte"),
    bookmarks: () => import("./sections/BookmarksPage.svelte"),
    profiles: () => import("./sections/ProfilesPage.svelte"),
    search: () => import("./sections/SearchPage.svelte"),
    privacy: () => import("./sections/PrivacyPage.svelte"),
    network: () => import("./sections/NetworkPage.svelte"),
    autofill: () => import("./sections/AutofillPage.svelte"),
    downloads: () => import("./sections/DownloadsPage.svelte"),
    shortcuts: () => import("./sections/KeyboardPage.svelte"),
    features: () => import("./sections/FeaturesPage.svelte"),
    focus: () => import("./sections/FocusPage.svelte"),
    work: () => import("./sections/WorkPage.svelte"),
    ai: () => import("./sections/AiPage.svelte"),
    skills: () => import("./sections/SkillsPage.svelte"),
    memory: () => import("./sections/MemoryPage.svelte"),
    sites: () => import("./sections/SitesPage.svelte"),
    mcp: () => import("./sections/ConnectionsPage.svelte"),
    performance: () => import("./sections/PerformancePage.svelte"),
    account: () => import("./sections/AccountPage.svelte"),
    about: () => import("./sections/AboutPage.svelte"),
  };
  // A section this build does not offer opens the first one instead; one
  // that left with Work and AI opens the Work page, where they come back.
  let offered = $derived(shownSections());
  let current = $derived.by(() => {
    const wanted = sections.find((section) => section.id === state.section());
    return (
      offered.find((section) => section === wanted) ??
      offered.find((section) => wanted?.group === "work" && section.id === "work") ??
      offered[0]!
    );
  });
  let loader = $derived(current.id in loaders ? loaders[current.id as keyof typeof loaders] : null);
  let results = $derived(searchSettings(state.query()));
  let content: HTMLElement;
  let focusedRevision = -1;
  async function focusTarget() {
    const revision = state.selectionRevision();
    if (focusedRevision === revision) return;
    await tick();
    if (!content || revision !== state.selectionRevision() || focusedRevision === revision) return;
    const target = state.highlighted();
    const row = target
      ? [...content.querySelectorAll<HTMLElement>("[data-setting]")].find(
          (element) => element.dataset.setting === target,
        )
      : null;
    if (target && !row) return;
    focusedRevision = revision;
    content
      .querySelectorAll<HTMLElement>("[data-highlighted]")
      .forEach((element) => delete element.dataset.highlighted);
    if (row) {
      row.dataset.highlighted = "true";
      row.tabIndex = -1;
      // Scroll inside `content` only: `scrollIntoView` also scrolls
      // `documentElement` when the target stays below center, sliding the
      // Settings sidebar header off the top.
      const bounds = content.getBoundingClientRect();
      const targetBounds = row.getBoundingClientRect();
      content.scrollTop +=
        targetBounds.top - bounds.top - (bounds.height - targetBounds.height) / 2;
      row.focus({ preventScroll: true });
    } else if (!state.query()) {
      content.scrollTop = 0;
      content.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
    }
  }
  $effect(() => {
    state.selectionRevision();
    state.section();
    state.highlighted();
    void focusTarget();
  });
  onMount(() => {
    const observer = new MutationObserver(() => {
      if (state.highlighted()) void focusTarget();
    });
    // A row that already exists can become the target after a list loads.
    observer.observe(content, {
      childList: true,
      subtree: true,
      attributeFilter: ["data-setting"],
    });
    return () => observer.disconnect();
  });
</script>

<section class="settings-shell" aria-label={m.settings_title()}>
  <div class="settings-content scrolls" bind:this={content}>
    <div class="settings-page">
      {#key state.query() ? "search" : current.id}<div class="settings-view">
          <header class="settings-page-heading">
            <h1 tabindex="-1">
              {state.query() ? m.settings_search_results() : current.title()}
            </h1>
            {#if !state.query() && current.description()}<p>{current.description()}</p>{/if}
          </header>
          {#if preferences.saveFailed()}<div class="settings-feedback" role="alert">
              {m.settings_save_error()}
            </div>{/if}
          {#if state.query()}
            {#if results.length === 0}<EmptyState
                title={m.settings_no_results()}
                description={m.settings_no_results_desc()}
                >{#snippet icon()}<Icon
                    icon={Search01Icon}
                    size={24}
                  />{/snippet}{#snippet action()}<Button onclick={() => state.setQuery("")}
                    >{m.settings_clear_search()}</Button
                  >{/snippet}</EmptyState
              >
            {:else}<div class="settings-results">
                {#each results as result (result.id)}<button
                    type="button"
                    onclick={() => {
                      if (result.target === EXTENSIONS_TARGET) void browser.open("extensions");
                      else state.select(result.section as SettingsSection, result.target);
                    }}
                    ><span
                      ><span class="settings-result-section"
                        >{result.section === "browser"
                          ? m.settings_browser()
                          : offered.find((section) => section.id === result.section)?.title()}</span
                      ><strong>{result.label()}</strong><small>{result.description()}</small></span
                    ><Icon icon={ArrowRight01Icon} size={16} /></button
                  >{/each}
              </div>{/if}
          {:else if current.id === "newtab"}<NewTabPage />
          {:else if loader}<LazyView
              {loader}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
            >{/if}
        </div>{/key}
      <span class="sr-only" role="status">{preferences.saving() ? m.settings_saving() : ""}</span>
    </div>
  </div>
</section>
