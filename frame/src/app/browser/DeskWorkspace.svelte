<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  import {
    stage as deskStage,
    environmentSession,
    type DeskComposer,
  } from "$domain/work-environment";
  import { loadWorkEnvironmentWorkspace } from "$features/work";
  import { loadHomeSearchGroups, type HomeSearchStage } from "$features/home";
  import type { DeskStage } from "$features/newtab";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";

  let {
    profile,
    space,
    desk,
    search,
    stage,
    onfold,
    oncomposer,
    onfield,
    oncanvasready,
  }: {
    profile: string;
    space: string;
    desk: string;
    search: HomeSearchStage;
    stage: DeskStage;
    onfold?: (area: string, headRect: DOMRect) => void;
    oncomposer: (composer: DeskComposer | null) => void;
    onfield: (agent?: boolean) => void;
    oncanvasready: (enter: (() => void) | null) => void;
  } = $props();

  const session = untrack(() => environmentSession(profile, space, desk));
  onMount(() => {
    void session?.start(m.work_env_default_title());
    return () => session?.stopObserving();
  });
  const visibleSearch = $derived.by(() => {
    const focus = deskStage.focus;
    const ids = new SvelteSet<string>();
    if (focus?.kind === "search") ids.add(focus.element);
    for (const element of session?.snapshot?.elements ?? []) {
      if (
        element.reference.kind === "search" &&
        (focus?.kind === "task"
          ? element.area === focus.area
          : focus?.kind === "search" && focus.element === element.id)
      )
        ids.add(element.reference.search);
    }
    const filter = (day: typeof search.home.today) => ({
      ...day,
      entries: day.entries.filter((e) => ids.has(e.id)),
    });
    return {
      ...search,
      open: [...ids],
      home: { today: filter(search.home.today), earlier: search.home.earlier.map(filter) },
    };
  });
  let focus = $state<(id: string) => void>();
</script>

<LazyView
  loader={loadHomeSearchGroups}
  loadingLabel={m.surface_loading()}
  failureLabel={m.surface_render_failed()}
  retryLabel={m.surface_retry()}
>
  {#snippet children(Groups)}<Groups
      stage={visibleSearch}
      focus={(id) => focus?.(id)}
      onfield={() => onfield()}
      top={stage.top}
      bottom={72}
    >
      {#snippet children(groups, keyboard, firstSearch)}
        {#if session}
          <LazyView
            loader={loadWorkEnvironmentWorkspace}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
          >
            {#snippet children(Workspace)}<Workspace
                {session}
                tabs={tabs.listedTabs()}
                spaceName={tabs.spaces().find((entry) => entry.id === space)?.name ?? ""}
                currentTabId={tabs.activeId()}
                aiEnabled={preferences.value("ai.enabled") !== "false"}
                agentEnabled={preferences.enabled("work")}
                homeModel={search.home}
                {groups}
                {keyboard}
                {firstSearch}
                revealSearch={search.centre}
                insetTop={stage.top}
                onviewport={stage.onviewport}
                onwork={stage.onwork}
                onenteragent={() => onfield(true)}
                {onfold}
                onfield={() => onfield()}
                {oncomposer}
                {oncanvasready}
                onfocusstop={(next) => (focus = next)}
                onnewtab={tabs.open}
              />{/snippet}
          </LazyView>
        {:else}
          <p role="status">{m.work_env_preparing()}</p>
        {/if}
      {/snippet}
    </Groups>{/snippet}
</LazyView>
