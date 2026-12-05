<script lang="ts">
  import { untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import { surface } from "$domain/surface";
  import { preferences } from "$domain/preferences";
  import type { SessionStartAsk } from "$domain/sessions";
  import { environmentSession, type DeskComposer } from "$domain/work-environment";
  import { loadWorkEnvironmentWorkspace, type DeskCamera } from "$features/work";
  import { loadHomeSearchGroups, type HomeSearchStage } from "$features/home";
  import type { DeskStage } from "$features/newtab";
  import type { CanvasSearchGroup, DeskWork, Viewport } from "$shared/canvas";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";

  let {
    profile,
    space,
    desk,
    search,
    startAgent = false,
    onstarttaken,
    openSession = null,
    onsessiontaken,
    stage,
    oncomposer,
    onfield,
    oncanvasready,
    onread,
  }: {
    profile: string;
    space: string;
    desk: string;
    search: HomeSearchStage;
    startAgent?: boolean | SessionStartAsk;
    onstarttaken?: () => void;
    /** A session whose working view opens over the desk. */
    openSession?: string | null;
    onsessiontaken?: () => void;
    stage: DeskStage;
    oncomposer: (composer: DeskComposer | null) => void;
    onfield: (agent?: boolean) => void;
    oncanvasready: (enter: () => void) => void;
    onread?: () => void;
  } = $props();

  const session = untrack(() => environmentSession(profile, space, desk));
  // Back from a browser page, the desk is read once native has taken the page
  // down: before that native keeps the page in front and refuses the desk.
  $effect(() => {
    if (!session || surface.returnPending()) return;
    untrack(() => void session.start(m.work_env_default_title()));
    return () => {
      const view = leaving;
      const saved = session.viewDraft?.view ?? session.snapshot?.view;
      if (view && saved)
        session.checkpoint({
          ...saved,
          x: Math.round(view.x),
          y: Math.round(view.y),
          zoom_milli: Math.round(view.zoom * 1000),
        });
      leaving = null;
      session.stopObserving();
    };
  });
  let focus = $state<(id: string) => void>();
  let deskCamera = $state.raw<DeskCamera | null>(null);
  let camera = $state.raw<Viewport | null>(null);
  let moving = $state(false);
  let agents = $state.raw<readonly CanvasSearchGroup[]>([]);
  let work = $state.raw<DeskWork | null>(null);
  let leaving: Viewport | null = null;
  function rested(view: Viewport) {
    moving = false;
    if (camera?.x !== view.x || camera.y !== view.y || camera.zoom !== view.zoom) camera = view;
  }
</script>

<LazyView
  loader={loadHomeSearchGroups}
  loadingLabel={m.surface_loading()}
  failureLabel={m.desk_show_failed()}
  fill
  retryLabel={m.surface_retry()}
>
  {#snippet children(Groups)}<Groups
      stage={search}
      focus={(id) => focus?.(id)}
      onfield={() => onfield()}
      top={stage.top}
      bottom={stage.foot}
      {camera}
      {moving}
      {deskCamera}
      extra={agents}
      {work}
    >
      {#snippet children(groups, keyboard, firstSearch, searchOpen)}
        {#if session}
          <LazyView
            loader={loadWorkEnvironmentWorkspace}
            loadingLabel={m.surface_loading()}
            failureLabel={m.desk_show_failed()}
            fill
            retryLabel={m.surface_retry()}
          >
            {#snippet children(Workspace)}<Workspace
                {session}
                {startAgent}
                {onstarttaken}
                {openSession}
                {onsessiontaken}
                tabs={tabs.listedTabs()}
                spaceName={tabs.spaces().find((entry) => entry.id === space)?.name ?? ""}
                currentTabId={tabs.activeId()}
                aiEnabled={preferences.value("ai.enabled") !== "false"}
                agentEnabled={preferences.enabled("work")}
                {groups}
                {searchOpen}
                {keyboard}
                {firstSearch}
                revealSearch={search.centre}
                fitRequest={search.fit}
                insetTop={stage.top}
                onviewrest={rested}
                onviewport={(view, local) => {
                  leaving = local ? view : null;
                  if (local) moving = true;
                  // The desk's own moves (opening, gliding to a moment) rest nowhere else.
                  if (!local) rested(view);
                  stage.onviewport(view);
                }}
                onwork={stage.onwork}
                onenteragent={() => onfield(true)}
                {oncomposer}
                {oncanvasready}
                {onread}
                onfocusstop={(next) => (focus = next)}
                oncamera={(next) => (deskCamera = next)}
                onagents={(next) => (agents = next)}
                ondeskwork={(next) => (work = next)}
                onnewtab={tabs.open}
              />{/snippet}
          </LazyView>
        {:else}
          <p role="status">{m.work_env_preparing()}</p>
        {/if}
      {/snippet}
    </Groups>{/snippet}
</LazyView>
