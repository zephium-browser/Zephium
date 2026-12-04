<script lang="ts">
  import { untrack } from "svelte";
  import type { PanelHostProps } from "../tool-views";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { loadTasksHost, loadTasksTool, type TasksModel } from "$features/tasks";
  import LazyView from "$shared/ui/LazyView";
  import Icon from "$shared/ui/Icon";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import IconButton from "$shared/ui/IconButton";
  import { ArrowDown01Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  import NeedsYouLead from "../NeedsYouLead.svelte";

  let props: PanelHostProps = $props();

  // The host owns the model so the frame's title, search and More menu read the
  // same state the list is drawn from. The place is kept in the tool's filter.
  type Host = Awaited<ReturnType<typeof loadTasksHost>>;
  let host = $state.raw<Host | null>(null);
  let model = $state.raw<TasksModel | null>(null);
  $effect(() => {
    const owner = props.profile;
    return untrack(() => {
      let current: TasksModel | null = null;
      let live = true;
      void loadTasksHost().then((loaded) => {
        if (!live) return;
        host = loaded;
        current = new loaded.TasksModel(owner, {
          place: loaded.readPlace(props.state.filter),
          query: props.state.query,
          onplace: (place) => props.edit({ filter: loaded.writePlace(place) }),
        });
        model = current;
        void current.start();
      });
      return () => {
        live = false;
        current?.dispose();
        model = null;
      };
    });
  });

  $effect(() => {
    const value = props.state.query;
    untrack(() => model?.search(value));
  });

  const expanded = $derived(tools.isExpanded());
  const toggle = () => (expanded ? tools.fold() : tools.expand());

  let places = $derived(host && model ? host.navMenu(model) : []);
  let more = $derived.by<MenuEntry[]>(() => {
    if (!model) return [];
    const entries: MenuEntry[] = [
      { kind: "item", id: "p:done", label: m.tasks_place_done() },
      { kind: "item", id: "p:trash", label: m.tasks_place_trash() },
    ];
    const kind = model.place.kind;
    if (expanded && (kind === "project" || kind === "area")) {
      entries.push({ kind: "separator" });
      entries.push({ kind: "item", id: "l:list", label: m.tasks_view_list() });
      entries.push(
        kind === "project"
          ? { kind: "item", id: "l:board", label: m.tasks_view_board() }
          : { kind: "item", id: "l:timeline", label: m.tasks_view_timeline() },
      );
    }
    return entries;
  });

  function choose(id: string) {
    if (!host || !model) return;
    if (props.state.query) props.edit({ query: "" });
    model.go(host.placeOf(id));
  }

  function act(id: string) {
    if (!model) return;
    if (id === "p:done") model.go({ kind: "done" });
    else if (id === "p:trash") model.go({ kind: "trash" });
    else if (id === "l:list" || id === "l:board" || id === "l:timeline")
      model.layout = id.slice(2) as TasksModel["layout"];
  }

  // The search band is drawn only when asked for in the panel: "/" or ⌘F opens it with
  // the caret in it, and Escape on an empty field folds it away again.
  let asked = $state(false);
  const searching = $derived(asked || !!props.state.query);
  function focusSearch() {
    asked = true;
    requestAnimationFrame(() =>
      document
        .querySelector<HTMLInputElement>(
          '.shared-tool[data-tool="tasks"] .shared-tool-search input',
        )
        ?.focus(),
    );
  }
</script>

<ToolFrame
  {...props}
  caption={false}
  scrolls={false}
  sheet={{ expanded, toggle }}
  canCompose={!!model}
  {more}
  moreLabel={m.task_more()}
  onmore={act}
  searchLabel={m.tool_search_tasks()}
  searchOpen={searching || expanded}
  searchFocus={searching}
  onsearchdismiss={() => {
    props.edit({ query: "" });
    asked = false;
  }}
  onsearchidle={() => (asked = false)}
>
  {#snippet actions()}{#if !searching && !expanded}<IconButton
        icon={Search01Icon}
        label={m.tool_search_tasks()}
        onclick={focusSearch}
      />{/if}{/snippet}
  {#snippet heading()}
    <!-- The title is the place: one control instead of a name and a band of tabs under it. -->
    <Menu
      label={m.tasks_view_as()}
      entries={places}
      side="bottom"
      align="start"
      triggerClass="task-scope"
      onselect={choose}
    >
      {#snippet trigger()}<span
          >{host && model ? host.placeTitle(model) : m.tasks_place_today()}</span
        ><Icon icon={ArrowDown01Icon} size={13} />{/snippet}
    </Menu>
  {/snippet}
  {#if tabs.profile()?.kind !== "incognito"}<NeedsYouLead />{/if}
  {#if model}{@const tool = model}<LazyView
      loader={loadTasksTool}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}
      >{#snippet children(Tasks)}<Tasks
          model={tool}
          sheet={expanded}
          composing={props.state.composing}
          privateWindow={tabs.profile()?.kind === "incognito"}
          oncompose={(open: boolean) => props.edit({ composing: open })}
          onsearch={focusSearch}
          onexpand={() => tools.expand()}
        />{/snippet}</LazyView
    >{/if}
</ToolFrame>

<style>
  /* One edge runs down the panel: the place's title, the search glass, the
     composer and every row's check start at the same inset. */
  :global(.shared-tool[data-tool="tasks"] .shared-tool-header) {
    gap: 4px;
    padding-inline: 18px 12px;
  }

  :global(.shared-tool[data-tool="tasks"] .shared-tool-controls) {
    padding: 0 8px 6px;
  }

  :global(.shared-tool[data-tool="tasks"] .shared-tool-search) {
    gap: 12px;
    height: 32px;
    box-sizing: border-box;
    padding: 0 10px 0 11px;
  }

  :global(.task-scope) {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
    max-width: 100%;
    min-width: 0;
    height: 26px;
    margin-inline: -6px auto;
    padding-inline: 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 14px;
    font-weight: 550;
    letter-spacing: -0.015em;
    text-align: start;
    cursor: default;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  :global(.task-scope span) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.task-scope:hover),
  :global(.task-scope[data-state="open"]) {
    background: var(--color-fill-hover);
  }

  :global(.task-scope:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }
</style>
