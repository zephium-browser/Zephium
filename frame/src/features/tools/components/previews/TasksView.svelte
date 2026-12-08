<script lang="ts">
  import { untrack } from "svelte";
  import type { PanelHostProps } from "../tool-views";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { loadTasksHost, loadTasksTool, type TasksModel } from "$features/tasks";
  import LazyView from "$shared/ui/LazyView";
  import type { MenuEntry } from "$shared/ui/Menu";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  import NeedsYouLead from "../NeedsYouLead.svelte";

  let props: PanelHostProps = $props();
  const FULL_KEYS = IS_MAC ? "⌘↩" : "Ctrl+Enter";

  // The host owns the model so the frame's title, views and search read the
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

  // Folded, the title is the place and opens the places. Grown into a sheet,
  // the places stand in the sheet's own list, so the title is the tool's name
  // and opens only how a project or an area is laid out.
  let views = $derived.by<MenuEntry[]>(() => {
    if (!host || !model) return [];
    if (!expanded)
      return [
        ...host.navMenu(model),
        { kind: "separator" },
        { kind: "item", id: "frame:expand", label: m.tool_open_full(), hint: FULL_KEYS },
      ];
    const kind = model.place.kind;
    if (kind !== "project" && kind !== "area") return [];
    const layout = model.layout;
    return [
      { kind: "item", id: "l:list", label: m.tasks_view_list(), checked: layout === "list" },
      kind === "project"
        ? { kind: "item", id: "l:board", label: m.tasks_view_board(), checked: layout === "board" }
        : {
            kind: "item",
            id: "l:timeline",
            label: m.tasks_view_timeline(),
            checked: layout === "timeline",
          },
    ];
  });

  function choose(id: string) {
    if (!host || !model) return;
    if (id === "frame:expand") return toggle();
    if (id === "l:list" || id === "l:board" || id === "l:timeline") {
      model.layout = id.slice(2) as TasksModel["layout"];
      return;
    }
    if (props.state.query) props.edit({ query: "" });
    model.go(host.placeOf(id));
  }

  function focusSearch() {
    document
      .querySelector<HTMLInputElement>('.shared-tool[data-tool="tasks"] input[type="search"]')
      ?.focus();
  }
</script>

<ToolFrame
  {...props}
  caption={false}
  scrolls={false}
  title={expanded ? undefined : host && model ? host.placeTitle(model) : m.tasks_place_today()}
  views={views.length
    ? { label: expanded ? m.tasks_view_as() : m.tasks_places(), entries: views, onselect: choose }
    : undefined}
  sheet={{ expanded, toggle }}
  canCompose={!!model}
  searchLabel={m.tool_search_tasks()}
  searchFocus={false}
  onsearchdismiss={() => props.edit({ query: "" })}
>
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
