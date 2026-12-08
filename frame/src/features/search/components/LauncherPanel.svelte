<script module lang="ts">
  import type { Snippet } from "svelte";
  export { default as TabSwitcher } from "./TabSwitcher.svelte";

  /** Task mode, composed by the host: its line in the field and its reading in the
   *  sheet. Switching keeps the words: `take` receives them, `give` hands them back. */
  export type LauncherTask = {
    field: Snippet;
    body: Snippet;
    take: (text: string) => void;
    give: () => string;
  };
</script>

<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onMount, tick, untrack } from "svelte";
  import { Globe02Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { PanelMode, PanelState, ToolKind } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import FavIcon from "$shared/ui/FavIcon";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import { favicons } from "$domain/favicons";
  import { IS_MAC, IS_WINDOWS } from "$shared/platform";
  import ResultList from "./ResultList.svelte";
  import LauncherActions, { ACTIONS_ID, type LauncherAction } from "./LauncherActions.svelte";
  import { launcherDestinations } from "../lib/destinations";
  import {
    createSearchSurface,
    type Destination,
    type SurfaceRow,
  } from "../lib/search-surface.svelte";

  let {
    context = null,
    onTool = () => {},
    onDismiss = () => {},
    onCapture,
    hidden = [],
    destinations = launcherDestinations((kind) => !hidden.includes(kind)),
    onAgent,
    task,
    onMode = () => {},
  }: {
    /** The current presentation. The launcher stays mounted while hidden and
     *  binds each new session as it is shown. */
    context?: PanelState | null;
    onTool?: (tool: ToolKind) => void;
    onDismiss?: () => void;
    /** Saves the typed line as a task; resolves to the saved title, or null. */
    onCapture?: (text: string) => Promise<string | null>;
    /** Destinations whose feature is switched off. */
    hidden?: readonly string[];
    destinations?: Destination[];
    /** ⌘Enter on a page: the words go to the agent with this page attached.
     *  Absent, the key does nothing rather than mean something else. */
    onAgent?: (text: string) => void;
    /** Offers Task beside Search; absent, the launcher only searches. */
    task?: LauncherTask;
    /** Asks native for the other mode; the change arrives as the next presentation. */
    onMode?: (mode: PanelMode) => void;
  } = $props();

  const MOD = IS_MAC ? "⌘" : "Ctrl";
  const keys = {
    open: ["↵"],
    background: [MOD, "↵"],
    copy: IS_MAC ? ["⇧", "⌘", "C"] : ["Ctrl", "Shift", "C"],
    capture: IS_MAC ? ["⌥", "↵"] : ["Alt", "↵"],
  };

  const surface = createSearchSurface({
    tabId: null,
    destinations: untrack(() => destinations),
    onTool: (tool) => onTool(tool),
    // With Task offered, "Add to Tasks" switches to it instead of saving blind.
    onCapture: untrack(() => onCapture ?? (task ? () => Promise.resolve(null) : undefined)),
    captureKeys: keys.capture,
    sitesOnly: () => !!context?.mini,
  });

  // Geometry the native shapes are placed from. Kept as numbers rather than
  // read back from the DOM, so a report never depends on a frame mid-motion.
  const LAUNCHER_FIELD = 60;
  /** Over a page the field is the desk's: its notch height and its words. */
  const PAGE_FIELD = 52;
  const GAP = 10;
  /** The shapes' width. Native widens the window around it to leave room for
   *  their shadow, so the margin is whatever it left. */
  const WIDTH = 680;
  /** The room native leaves round its shapes for their shadow. */
  const SHAPE_INSET = 40;
  const LAUNCHER_FOOTER = 52;
  /** Mirrors the native ceiling on the launcher window: this, or the work
   *  area less a margin above and below on a display too short for it. */
  const WINDOW_MAX = 600;
  const WINDOW_MARGIN = 24;

  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();
  let content = $state<HTMLElement>();
  let contentHeight = $state(0);
  let windowWidth = $state(0);
  let windowHeight = $state(0);
  /** The display's usable height. The window is placed before it moves there,
   *  so this is re-read whenever the window is resized or presented. */
  let workHeight = $state(screen.availHeight);
  let menu = $state(false);
  let menuHeight = $state(0);
  let menuItem = $state<string>();
  let commandHeld = $state(false);
  /** The launcher is arriving; its content settles in with the glass. */
  let entering = $state(false);
  let arrival: ReturnType<typeof setTimeout> | undefined;
  /** Matches the native arrival, which is the longest thing moving. */
  const ARRIVAL_MS = 460;
  let material = $state(document.documentElement.dataset.material ?? "none");

  // Native draws glass or vibrancy as two shapes behind the content. Anything
  // else, including reduced transparency, is one card the page draws itself.
  let detached = $derived(material === "liquid_glass" || material === "vibrancy");
  /** Opened over a page to change its address: the one field, placed on the
   *  main view by native at the notch's width, with the field's rows. */
  let paged = $derived(!!context?.seed_tab && !context.mini);
  let FIELD = $derived(paged ? PAGE_FIELD : LAUNCHER_FIELD);
  let FOOTER = $derived(paged ? 0 : LAUNCHER_FOOTER);
  let inset = $derived(
    detached ? (paged ? SHAPE_INSET : Math.max(0, (windowWidth - WIDTH) / 2)) : 0,
  );
  let gap = $derived(detached ? GAP : 0);
  let nativeClip = $derived(IS_WINDOWS && !detached);
  let ceiling = $derived(Math.max(1, Math.min(WINDOW_MAX, workHeight - 2 * WINDOW_MARGIN)));
  let sheetMax = $derived(
    Math.max(0, (nativeClip ? windowHeight : ceiling) - 2 * inset - FIELD - gap),
  );
  let sheetHeight = $derived(
    Math.min(sheetMax, Math.max(contentHeight + FOOTER, menu ? menuHeight + FOOTER + 8 : 0)),
  );

  let taskMode = $derived(!!task && context?.mode === "task" && !context.mini);
  let switchable = $derived(!!task && !paged && !context?.mini);
  let modeSwitch = $state<HTMLElement>();
  /** The switch shows the mode native is in; a choice moves it only once native agrees. */
  let modeValue = $derived(taskMode ? "task" : "search");
  function chooseMode(value: string) {
    modeValue = taskMode ? "task" : "search";
    onMode(value === "task" ? "task" : "search");
  }
  const focusSwitch = () =>
    modeSwitch?.querySelector<HTMLElement>('[role="radio"][tabindex="0"]')?.focus();
  /** Search's "Add to Tasks" opens Task with the words, where Rust reads them first. */
  function capture() {
    if (!task) return void surface.capture();
    if (surface.query.trim()) onMode("task");
  }
  let home = $derived(!surface.query.trim());
  let announcement = $derived(
    taskMode
      ? ""
      : surface.empty
        ? m.panel_no_results()
        : !home && !surface.pending && surface.rows.length
          ? m.launcher_results_count({ count: surface.rows.length })
          : "",
  );
  let row = $derived(surface.selectedRow);
  let primary = $derived(primaryLabel(row));
  let lead = $derived.by(() => {
    const completed = surface.completedRow?.result;
    const image = completed ? favicons.image(completed.icon) : null;
    if (image) return { image, tone: favicons.tone(completed?.icon) };
    return { icon: surface.rows[0]?.result?.kind === "url" ? Globe02Icon : Search01Icon };
  });
  let actions = $derived.by<LauncherAction[]>(() => {
    const available: LauncherAction[] = [];
    if (row)
      available.push({ id: "open", label: primary, keys: keys.open, run: () => surface.submit() });
    if (surface.addressable) {
      if (!context?.mini)
        available.push({
          id: "background",
          label: m.launcher_open_background(),
          keys: keys.background,
          run: () => surface.submit(true),
        });
      available.push({
        id: "copy",
        label: m.launcher_copy_link(),
        keys: keys.copy,
        run: () => void surface.copy(),
      });
    }
    if (surface.capturable && row?.id !== "capture:task")
      available.push({
        id: "capture",
        label: m.launcher_add_task(),
        keys: keys.capture,
        run: capture,
      });
    return available;
  });

  function primaryLabel(target: SurfaceRow | null) {
    if (!target) return m.launcher_open();
    if (target.id === "capture:task") return m.launcher_add_task();
    if (target.calculation) return m.launcher_copy_answer();
    switch (target.result?.kind) {
      case "tab":
        return target.result.action.type === "OpenUrl"
          ? m.launcher_open()
          : m.launcher_switch_tab();
      case "search":
      case "suggestion":
      case "search_history":
        return m.launcher_search();
      case "note":
        return m.launcher_open_note();
      case "command":
        return m.launcher_run();
      default:
        return m.launcher_open();
    }
  }

  /** Only an action that failed says so: a search native could not answer
   *  still offers what was typed, as its own row. */
  function failure() {
    if (context?.capture_refusal) return m.capture_refused_private();
    if (context?.error || surface.failed) return m.panel_action_failed();
    return null;
  }

  // One session per presentation. Binding happens while the window is being
  // ordered in, so the field is focused and the list is already the right one
  // on the first frame the user sees.
  let bound: string | null = null;
  $effect(() => {
    const next = context;
    untrack(() => {
      if (next?.visible) {
        if (bound === next.session_id) return;
        bound = next.session_id;
        menu = false;
        workHeight = screen.availHeight;
        entering = !IS_WINDOWS;
        clearTimeout(arrival);
        if (entering) arrival = setTimeout(() => (entering = false), ARRIVAL_MS);
        // Editing a page's address opens on that address, selected, so typing
        // replaces it and Return goes back to it.
        surface.begin(next);
        // The seeded value must reach the DOM before selection is applied.
        void tick().then(() => {
          if (
            bound !== next.session_id ||
            !context?.visible ||
            context.session_id !== next.session_id ||
            !input?.isConnected
          )
            return;
          input.focus();
          input.select();
        });
      } else if (bound !== null) {
        bound = null;
        menu = false;
        commandHeld = false;
        surface.end();
      }
    });
  });

  // A mode change inside one presentation carries the words across; a new
  // presentation, such as one opened from a private window, carries nothing.
  let shownMode: { session: string; mode: PanelMode } | null = null;
  $effect(() => {
    const next = context;
    untrack(() => {
      if (!next?.visible || !task) {
        shownMode = null;
        return;
      }
      const mode = next.mode ?? "search";
      if (shownMode?.session === next.session_id && shownMode.mode !== mode) {
        if (mode === "task") task.take(surface.query);
        else {
          surface.changed(task.give());
          void tick().then(() => input?.focus());
        }
      }
      shownMode = { session: next.session_id, mode };
    });
  });

  $effect(() => {
    surface.setList(list);
  });
  $effect(() => {
    void surface.query;
    surface.applyCompletion(input);
  });
  $effect(() => {
    const element = content;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      contentHeight = entry!.borderBoxSize[0]!.blockSize;
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  // Native sizes the window and places its shapes from this. The field sits
  // `inset` from the top, the sheet `gap` below it; both run the full width
  // between the insets.
  let reported = "";
  $effect(() => {
    const width = windowWidth - 2 * inset;
    if (width <= 0) return;
    const top = inset + FIELD + gap;
    const layout = {
      height: Math.ceil(top + sheetHeight + inset),
      field: { x: inset, y: inset, width, height: FIELD },
      sheet: { x: inset, y: top, width, height: Math.ceil(sheetHeight) },
    };
    const key = JSON.stringify(layout);
    if (key === reported) return;
    const send = () => {
      reported = key;
      void commands.panelLayout(layout).catch(() => {
        if (reported === key) reported = "";
      });
    };
    // Hidden WebViews may stop animation frames. Store the next opening size
    // now, without waking the renderer or waiting on a suspended paint loop.
    if (!context?.visible) {
      send();
      return;
    }
    // Let Chromium paint the target rows before native uncovers more of the
    // fixed viewport. Coalesce replacements; hidden/suspended hosts run no loop.
    let paint = 0;
    const frame = requestAnimationFrame(() => {
      paint = requestAnimationFrame(send);
    });
    return () => {
      cancelAnimationFrame(frame);
      cancelAnimationFrame(paint);
    };
  });

  function runAction(action: LauncherAction) {
    menu = false;
    action.run();
  }

  function keydown(event: KeyboardEvent) {
    commandHeld = IS_MAC ? event.metaKey : event.ctrlKey;
    // WebKit ends a composition before the keydown that committed it, with
    // isComposing already false; that key still reports the IME's 229.
    if (event.defaultPrevented || surface.composing || isComposing(event)) return;
    // Task's line owns its keys; Tab from it reaches the mode switch.
    if (taskMode) {
      if (
        event.key === "Tab" &&
        !event.shiftKey &&
        (event.target as Element).closest?.(".capsule")
      ) {
        event.preventDefault();
        focusSwitch();
      }
      return;
    }
    if (event.key === "Backspace" && event.target === input && surface.backspace()) {
      event.preventDefault();
      return;
    }
    const mod = IS_MAC ? event.metaKey : event.ctrlKey;
    const key = event.key.toLowerCase();
    if (mod && key === "k" && !paged) {
      event.preventDefault();
      menu = !menu && actions.length > 0;
      return;
    }
    const menuOpen = menu;
    if (menu) {
      // The sheet owns navigation while it is open; anything else puts it
      // away and falls through to the field.
      if (event.key === "Escape") {
        event.preventDefault();
        menu = false;
        return;
      }
      if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Enter") return;
      menu = false;
    }
    // Like Spotlight, Tab does not take the keyboard out of the field.
    if (event.key === "Tab" && !menuOpen && event.target === input) {
      event.preventDefault();
      if (switchable && !event.shiftKey) focusSwitch();
      return;
    }
    // A focused button activates itself instead of running the field's row.
    if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
    if (paged && event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      // ⌘Enter is the agent's, ⌥Enter a results page in a new page, Enter this page.
      if (mod) {
        const text = surface.query.trim();
        if (text && onAgent) onAgent(text);
      } else surface.submit(event.altKey);
      return;
    }
    if (paged && event.key === "Escape") {
      event.preventDefault();
      onDismiss();
      return;
    }
    const numbered = mod && !event.shiftKey && !event.altKey ? Number(key) : NaN;
    if (!paged && !context?.mini && numbered >= 1 && numbered <= destinations.length) {
      event.preventDefault();
      onTool(destinations[numbered - 1]!.kind);
      return;
    }
    const down = event.key === "ArrowDown" || (IS_MAC && event.ctrlKey && key === "n");
    const up = event.key === "ArrowUp" || (IS_MAC && event.ctrlKey && key === "p");
    if (down || up) {
      event.preventDefault();
      void surface.move(down ? 1 : -1);
    } else if (event.key === "Enter" && event.altKey) {
      event.preventDefault();
      capture();
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (task && surface.selectedRow?.id === "capture:task") capture();
      else surface.submit(mod);
    } else if (mod && event.shiftKey && key === "c") {
      event.preventDefault();
      void surface.copy();
    } else if (event.key === "Escape") {
      event.preventDefault();
      // Spotlight's order: the first press clears what was typed, the second
      // puts the launcher away.
      if (surface.query) {
        surface.changed("");
        input?.focus();
      } else onDismiss();
    }
  }

  onMount(() => {
    const refocus = () => input?.focus();
    window.addEventListener("focus", refocus);
    const materials = new MutationObserver(() => {
      material = document.documentElement.dataset.material ?? "none";
    });
    materials.observe(document.documentElement, { attributeFilter: ["data-material"] });
    const unmount = surface.mount();
    return () => {
      clearTimeout(arrival);
      window.removeEventListener("focus", refocus);
      materials.disconnect();
      unmount();
    };
  });
</script>

<svelte:window
  bind:innerWidth={windowWidth}
  bind:innerHeight={windowHeight}
  onresize={() => (workHeight = screen.availHeight)}
  onkeydown={keydown}
  onkeyup={(event) => (commandHeld = IS_MAC ? event.metaKey : event.ctrlKey)}
/>

<!-- The margin around the shapes is empty window. A click there is a click
     outside the launcher, and puts it away as one would. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="launcher"
  class:entering
  onpointerdown={(event) => {
    if (event.target === event.currentTarget) onDismiss();
    // A press anywhere but the field itself leaves the caret in it.
    else if (event.pointerType !== "touch" && !(event.target as Element).closest("input"))
      event.preventDefault();
  }}
  data-layout={detached ? "detached" : "fused"}
  data-native-clip={nativeClip}
  style:--inset={`${inset}px`}
>
  <div class="capsule" data-shortcut={surface.activeShortcut?.id} data-paged={paged}>
    {#if taskMode}{@render task!.field()}{:else}<span class="lead" aria-hidden="true"
        >{#if lead.image}<FavIcon image={lead.image} tone={lead.tone} size={16} lit />{:else}<Icon
            icon={lead.icon}
            size={paged ? 16 : 20}
          />{/if}</span
      ><input
        bind:this={input}
        value={surface.query}
        oninput={(event) => surface.changed(event.currentTarget.value)}
        oncompositionstart={surface.compositionStart}
        oncompositionend={(event) => surface.compositionEnd(event.currentTarget.value)}
        maxlength={2048}
        autocomplete="off"
        autocapitalize="off"
        autocorrect="off"
        spellcheck={false}
        placeholder={context?.mini ? m.panel_mini_placeholder() : m.panel_search_placeholder()}
        aria-label={surface.activeShortcut
          ? m.search_shortcut_label({ name: surface.activeShortcut.name })
          : context?.mini
            ? m.panel_mini_placeholder()
            : m.panel_search_placeholder()}
        role="combobox"
        aria-haspopup={menu ? "menu" : "listbox"}
        aria-controls={menu ? ACTIONS_ID : "launcher-results"}
        aria-expanded={menu || surface.rows.length > 0}
        aria-autocomplete="both"
        aria-activedescendant={menu
          ? menuItem
          : surface.selectedIndex >= 0
            ? `launcher-results-option-${surface.selectedIndex}`
            : undefined}
      />{/if}
  </div>
  <!-- Rows arrive without the focus moving to them, so a screen reader hears
       what came back from here. Quiet at home, where nothing was asked. -->
  <div class="sr-only" role="status">{announcement}</div>

  <div class="sheet" style:height={`${sheetHeight}px`} style:margin-top={`${gap}px`}>
    <div class="scroll" style:max-height={`${Math.max(0, sheetMax - FOOTER)}px`}>
      <div class="content" bind:this={content}>
        {#if taskMode}{@render task!.body()}{:else}
          {#if failure()}
            <div class="failure" role="alert">
              <span>{failure()}</span>
              <button type="button" onclick={surface.retry}>{m.panel_retry()}</button>
            </div>
          {/if}
          <ResultList
            rows={surface.rows}
            selected={surface.selectedId}
            query={surface.answered}
            listId="launcher-results"
            busy={surface.pending}
            variant={paged ? "field" : "launcher"}
            dense={paged}
            bind:ref={list}
            onhover={surface.hover}
            onrun={(target, background) =>
              task && target.id === "capture:task"
                ? capture()
                : surface.activate(target, background)}
          />
          {#if surface.empty}<p class="empty">{m.panel_no_results()}</p>{/if}
          {#if surface.error === "too_long"}<p class="note">{m.field_too_long()}</p>{/if}
        {/if}
      </div>
    </div>

    {#if !paged}<footer>
        {#if switchable}<div class="mode" bind:this={modeSwitch}>
            <SegmentedControl
              label={m.capture_mode()}
              options={[
                { value: "search", label: m.capture_mode_search() },
                { value: "task", label: m.capture_mode_task() },
              ]}
              bind:value={modeValue}
              size="compact"
              full
              onchange={chooseMode}
            />
          </div>{/if}
        {#if taskMode}<div class="start"></div>
          <div class="actions">
            <span class="primary">{m.capture_add()}<kbd>↵</kbd></span><span
              class="rule"
              aria-hidden="true"
            ></span><span class="primary secondary"
              >{m.capture_notes()}<kbd>⇧</kbd><kbd>↵</kbd></span
            >
          </div>
        {:else}
          <div class="start" aria-live="polite">
            {#if surface.captured}<span class="status"
                >{m.launcher_captured({ title: surface.captured })}</span
              >{:else if surface.notice === "opened"}<span class="status"
                >{m.launcher_opened()}</span
              >{:else if surface.notice === "copied"}<span class="status"
                >{m.launcher_copied()}</span
              >{:else if surface.notice === "answer"}<span class="status"
                >{m.launcher_answer_copied()}</span
              >{:else if surface.running}<span class="status">{m.panel_opening()}</span
              >{:else if home && !context?.mini}
              <div class="destinations" role="group" aria-label={m.launcher_destinations()}>
                {#each destinations as destination (destination.kind)}
                  <button
                    type="button"
                    class="chip"
                    aria-keyshortcuts={destination.keys?.join("+")}
                    onpointerdown={(event) => event.preventDefault()}
                    onclick={() => onTool(destination.kind)}
                    ><Icon icon={destination.icon} size={15} /><span>{destination.label}</span
                    >{#if commandHeld && destination.keys}<kbd>{destination.keys.at(-1)}</kbd
                      >{/if}</button
                  >
                {/each}
              </div>
            {/if}
          </div>
          {#if row}<div class="actions">
              <span class="primary">{primary}<kbd>↵</kbd></span>
              {#if actions.length > 1}<span class="rule" aria-hidden="true"></span><button
                  type="button"
                  class="more"
                  aria-label={m.launcher_actions()}
                  aria-expanded={menu}
                  aria-haspopup="menu"
                  onpointerdown={(event) => event.preventDefault()}
                  onclick={() => (menu = !menu)}
                  >{m.launcher_actions()}<kbd>{MOD}</kbd><kbd>K</kbd></button
                >{/if}
            </div>{/if}
        {/if}
      </footer>{/if}

    {#if menu}<LauncherActions
        {actions}
        bind:height={menuHeight}
        onhighlight={(id) => (menuItem = id)}
        onrun={runAction}
        onclose={() => (menu = false)}
      />{/if}
  </div>
</div>

<style>
  /* Rows sit six points inside the glass sheet, so their corner is its 24
     less six. Inside a drawn card they follow the card's own corner, which
     on Windows lands on the system's 4-point list radius. */
  .launcher {
    --row-radius: var(--radius-card);

    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    padding: var(--inset);
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: none;
    user-select: none;
  }

  /* Without native shapes the page draws the launcher as one card, and the
     window supplies its shadow. On Windows the system also draws the rim at
     its own radius, which the card takes from the host. */
  .launcher[data-layout="fused"] {
    --row-radius: calc(var(--panel-radius, var(--radius-panel)) - 4px);

    height: fit-content;
    overflow: hidden;
    border-radius: var(--panel-radius, var(--radius-panel));
    background: color-mix(in srgb, var(--color-chrome) var(--wash-launcher), transparent);
    box-shadow: inset 0 0 0 1px var(--color-border-strong);
  }

  :global(:root:is([data-material="acrylic"], [data-material="mica"]))
    .launcher[data-layout="fused"] {
    box-shadow: none;
  }

  /* One wash covers the stable Windows renderer surface. The HWND alone
     owns its visible bottom edge and rounded rim, so a resize cannot reveal
     an untinted strip between independently sized CSS and native cards. */
  .launcher[data-native-clip="true"] {
    height: 100vh;
    border-radius: 0;
    box-shadow: none;
  }

  .capsule {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    height: 60px;
    padding: 0 24px 0 22px;
    color: var(--color-muted);
  }

  .note {
    margin: 0;
    padding: 2px 12px 8px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .lead {
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
  }

  input {
    min-width: 0;
    flex: 1;
    height: 100%;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font-size: 21px;
    letter-spacing: -0.016em;
    outline: none;
    caret-color: var(--color-text);
    user-select: text;
  }

  input::placeholder {
    color: var(--color-faint);
    opacity: 1;
  }

  input::selection {
    background: var(--color-fill-strong);
  }

  /* Over a page, the field is the desk's notch: its height and its words. */
  .capsule[data-paged="true"] {
    gap: 11px;
    height: 52px;
    padding: 0 18px;
  }

  .capsule[data-paged="true"] input {
    font-size: 15px;
    letter-spacing: -0.008em;
  }

  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: none;
    overflow: hidden;
  }

  /* Native moves the glass over this same interval and curve, so the content
     and its material settle together. */
  .launcher[data-layout="detached"] .sheet {
    transition: height 260ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .launcher[data-layout="fused"] .sheet {
    border-top: 1px solid var(--color-border);
  }

  .scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: none;
  }

  .scroll::-webkit-scrollbar {
    display: none;
  }

  /* Six points in from a 24-point sheet, so a row's 18-point corner is
     concentric with the glass around it. */
  .content {
    padding: 6px 6px 0;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    height: 52px;
    padding: 0 10px 0 12px;
    font-size: 12.5px;
    color: var(--color-muted);
  }

  .start {
    flex: 1;
    min-width: 0;
  }

  .status {
    display: block;
    padding-inline-start: 6px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .destinations {
    display: flex;
    gap: 4px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 10px 0 9px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font-size: 12.5px;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .chip:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
    height: 34px;
    padding: 0 4px 0 14px;
    border-radius: var(--radius-capsule);

    /* A raised capsule on the sheet, lit along its edges like the glass. */
    background: var(--color-tile);
    box-shadow: var(--shine), var(--shadow-tile);
    color: var(--color-text);
    font-size: 12.5px;
    font-weight: 500;
  }

  .primary,
  .more {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
  }

  .primary {
    padding-inline-end: 6px;
  }

  .primary.secondary {
    padding-inline: 8px 6px;
    color: var(--color-muted);
  }

  .mode {
    flex: none;
    width: 132px;
  }

  .more {
    padding: 0 6px 0 8px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font-weight: 500;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .more:hover,
  .more[aria-expanded="true"] {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .rule {
    width: 1px;
    height: 14px;
    background: var(--color-border-strong);
  }

  kbd {
    display: inline-grid;
    place-items: center;
    box-sizing: border-box;
    min-width: 18px;
    height: 18px;
    padding: 0 4px;
    border-radius: 5px;

    /* Drawn keycaps: an outline the key sits in, never a filled chip. */
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--color-border-strong);
    color: var(--color-muted);
    font-family: var(--font-sans);
    font-size: 11px;
    font-weight: 500;
  }

  .primary > kbd:first-of-type,
  .more > kbd:first-of-type {
    margin-inline-start: 4px;
  }

  .empty {
    margin: 0;
    padding: 18px 14px 10px;
    font-size: 13.5px;
    color: var(--color-faint);
  }

  .failure {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 6px 6px 14px;
    font-size: 13px;
    color: var(--color-muted);
  }

  .failure button {
    height: 28px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
  }

  /* Arrival. The native glass grows the sheet out of the capsule; the content
     is revealed from the top at the same pace and its rows drift down into
     place a moment behind, so the list reads as poured rather than switched
     on. Where the page draws the card itself it simply scales in. */
  .launcher.entering .capsule > * {
    animation: arrive-fade 200ms var(--ease-out) both;
  }

  .launcher.entering[data-layout="detached"] .sheet {
    animation: arrive-reveal 420ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }

  .launcher.entering .scroll,
  .launcher.entering footer {
    animation: arrive-drift 360ms var(--ease-out) 60ms both;
  }

  .launcher.entering[data-layout="fused"] {
    animation: arrive-scale 220ms var(--ease-out) both;
  }

  @keyframes arrive-fade {
    from {
      opacity: 0;
    }
  }

  @keyframes arrive-reveal {
    from {
      clip-path: inset(0 0 100% 0 round 24px);
    }

    to {
      clip-path: inset(0 0 0 0 round 24px);
    }
  }

  @keyframes arrive-drift {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
  }

  @keyframes arrive-scale {
    from {
      opacity: 0;
      transform: scale(0.97);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .launcher[data-layout="detached"] .sheet,
    .chip,
    .more {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .launcher[data-layout="fused"] {
      border: 1px solid CanvasText;
    }

    .actions {
      border: 1px solid CanvasText;
    }
  }
</style>
