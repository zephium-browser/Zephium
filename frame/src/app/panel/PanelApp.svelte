<script lang="ts">
  import { installCloseService } from "$shared/lib/close";
  import { installChromeMenu } from "$shared/lib/chrome-menu";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import "$styles/panel.css";
  import { onMount, flushSync, tick, untrack } from "svelte";
  import type {
    PanelMode,
    PanelState,
    PanelIntent,
    TabSwitcherState,
    ToolKind,
  } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { events } from "$shared/ipc/native-events";
  import { theme } from "$domain/appearance";
  import { preferences } from "$domain/preferences";
  import { favicons } from "$domain/favicons";
  import { acceptPanelState } from "$features/panel";
  import { loadLauncherPanel } from "$features/search";
  import { loadCapture, type CaptureLine } from "$features/capture";
  import * as m from "$shared/i18n/messages";
  import { applyLanguage } from "$shared/lib/locale.svelte";
  import { TooltipLayer } from "$shared/ui/Tooltip";

  let presentation = $state<PanelState | null>(null);
  let Launcher = $state<Awaited<ReturnType<typeof loadLauncherPanel>>["default"] | null>(null);
  let Switcher = $state<Awaited<ReturnType<typeof loadLauncherPanel>>["TabSwitcher"] | null>(null);
  let failed = $state(false);
  let Capture = $state<Awaited<ReturnType<typeof loadCapture>> | null>(null);
  let line = $state.raw<CaptureLine | null>(null);
  let captures = $derived(line?.saving ? 1 : 0);
  $effect(() => {
    const state = presentation;
    if (!state || state.visible || captures !== 0) return;
    const timer = setTimeout(
      () => void commands.panelIntent({ type: "idle", revision: state.revision }).catch(() => {}),
      1000,
    );
    return () => clearTimeout(timer);
  });
  /** The switcher just put away. The window fades out over its last state,
   *  so that stays until the fade is over; the launcher only takes its place
   *  then, or as soon as it is called. */
  let leaving = $state<TabSwitcherState | null>(null);
  let left: ReturnType<typeof setTimeout> | undefined;
  const FADE_MS = 200;
  function apply(next: PanelState) {
    if (!acceptPanelState(presentation, next)) return;
    const switcher = presentation?.visible ? presentation.switcher : null;
    clearTimeout(left);
    flushSync(() => {
      leaving = !next.visible && switcher ? switcher : null;
      presentation = next;
      failed = false;
    });
    if (leaving) left = setTimeout(() => (leaving = null), FADE_MS);
  }
  async function intent(value: PanelIntent) {
    try {
      if (!(await commands.panelIntent(value))) failed = true;
    } catch {
      failed = true;
    }
  }
  onMount(installCloseService);
  onMount(() => installChromeMenu());
  onMount(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    let stopMotion: (() => void) | undefined;
    let liveMotion = false;
    let liveLanguage = false;
    const liveFeatures: string[] = [];
    const liveLook: string[] = [];
    const motionListener = events.uiCommand.listen(({ payload }) => {
      if (disposed) return;
      const look = theme.customizationKeys.find((key) => payload.startsWith(`preference.${key}=`));
      if (look) {
        liveLook.push(look);
        theme.customize(look, payload.slice(`preference.${look}=`.length));
      }
      const feature = FEATURES.find((key) => payload.startsWith(`preference.${key}.enabled=`));
      if (feature) {
        liveFeatures.push(feature);
        setFeature(feature, payload.endsWith("=false"));
      }
      if (payload.startsWith("preference.ui.language=")) {
        liveLanguage = true;
        void applyLanguage(payload.slice("preference.ui.language=".length));
      }
      if (
        payload === "preference.ui.reduce-motion=true" ||
        payload === "preference.ui.reduce-motion=false"
      ) {
        liveMotion = true;
        theme.setReducedMotion(payload.endsWith("=true"));
      }
    });
    const listener = events.panelState.listen((event) => {
      if (!disposed) apply(event.payload);
    });

    // Result rasters arrive just ahead of the results that reference them.
    const faviconsReady = favicons.init();
    void (async () => {
      try {
        // Listening comes first, so a setting changed while the reads below
        // are in flight is heard rather than lost between read and listener.
        [stop, stopMotion] = await Promise.all([listener, motionListener]);
        if (disposed) {
          stop();
          stopMotion();
          return;
        }
        // The launcher is loaded while the window is still hidden, and native
        // shows nothing before `panelReady`, so the first frame is never empty.
        // Asset loads and IPC share the WebKitGTK protocol request budget.
        const [launcher, capture] = await Promise.all([
          loadLauncherPanel(),
          loadCapture().catch(() => null),
          faviconsReady,
        ]);
        if (disposed) return;
        const [, [motion, language, notesOn, tasksOn, ...look]] = await Promise.all([
          theme.init(),
          Promise.all([
            commands.settingGet("ui.reduce-motion").catch(() => null),
            commands.settingGet("ui.language").catch(() => null),
            commands.settingGet("notes.enabled").catch(() => null),
            commands.settingGet("tasks.enabled").catch(() => null),
            ...theme.customizationKeys.map((key) => commands.settingGet(key).catch(() => null)),
          ]),
          preferences.init(),
        ]);
        if (disposed) return;
        Launcher = launcher.default;
        if (capture) {
          Capture = capture;
          line = new capture.CaptureLine();
        }
        Switcher = launcher.TabSwitcher;
        theme.customizationKeys.forEach((key, index) => {
          const value = look[index];
          if (!liveLook.includes(key) && value != null) theme.customize(key, value);
        });
        if (!liveMotion) theme.setReducedMotion(motion === "true");
        if (!liveLanguage) void applyLanguage(language);
        if (!liveFeatures.includes("notes")) setFeature("notes", notesOn === "false");
        if (!liveFeatures.includes("tasks")) setFeature("tasks", tasksOn === "false");
        await tick();
        if (disposed) return;
        void document.documentElement.getBoundingClientRect();
        const initial = await commands.panelReady();
        if (!disposed) {
          if (initial) apply(initial);
          else failed = true;
        }
      } catch {
        if (!disposed) failed = true;
      }
    })();
    return () => {
      disposed = true;
      clearTimeout(left);
      stop?.();
      stopMotion?.();
      preferences.dispose();
      favicons.dispose();
      theme.dispose();
    };
  });
  /** The launcher offers no way into a feature switched off. */
  const FEATURES = ["notes", "tasks"] as const;
  let off = $state<string[]>([]);
  function setFeature(feature: string, isOff: boolean) {
    off = isOff
      ? [...off.filter((key) => key !== feature), feature]
      : off.filter((key) => key !== feature);
  }
  function open(kind: ToolKind) {
    void intent({ type: "open", tool: kind });
  }
  /** Long enough to read that it landed, short enough not to wait on. */
  const CAPTURED_MS = 700;
  // One line per presentation. A mode switch inside it keeps the words; Task is
  // always bound to the profile native chose for it, never a private one.
  let begun: string | null = null;
  $effect(() => {
    const state = presentation;
    const current = line;
    if (!current || !state) return;
    untrack(() => {
      if (!state.visible) {
        if (begun !== null) current.end();
        begun = null;
        return;
      }
      const task = state.mode === "task";
      if (begun !== state.session_id) {
        begun = state.session_id;
        current.begin(task ? state.profile_id : null, state.capture_prefill ?? null);
      } else if (task) current.bind(state.profile_id);
    });
  });
  function setMode(mode: PanelMode) {
    const session = presentation?.session_id;
    if (session && presentation?.mode !== mode)
      void intent({ type: "set_mode", session_id: session, mode });
  }
  let dismissal: ReturnType<typeof setTimeout> | undefined;
  onMount(() => () => clearTimeout(dismissal));
  function committed(keep: boolean) {
    const session = presentation?.session_id;
    if (keep) return;
    clearTimeout(dismissal);
    dismissal = setTimeout(() => {
      if (presentation?.visible && presentation.session_id === session)
        void intent({ type: "dismiss" });
    }, CAPTURED_MS);
  }
  const ids = {
    reading: "capture-reading",
    list: "capture-places",
    option: (index: number) => `capture-place-${index}`,
    notes: "capture-notes",
  };
  let task = $derived(
    Capture && line && !off.includes("tasks")
      ? {
          field: taskField,
          body: taskBody,
          take: (text: string) => line?.take(text),
          give: () => line?.text ?? "",
        }
      : undefined,
  );
  let lineFocus = $state(0);
</script>

<TooltipLayer>
  <div
    class="panel-root"
    style:--panel-radius={`${presentation?.corner_radius ?? 20}px`}
    data-visible={presentation?.visible ?? false}
  >
    {#if failed}<div class="panel-error" role="alert">{m.panel_action_failed()}</div>{/if}
    <RenderBoundary title={m.surface_render_failed()} retryLabel={m.surface_retry()}>
      {#if Switcher && (presentation?.visible ? presentation.switcher : leaving)}
        <Switcher
          snapshot={(presentation?.visible ? presentation.switcher : leaving)!}
          frozen={!presentation?.visible}
        />
      {:else if !presentation?.switcher && Launcher}{#key off.join()}<Launcher
            context={presentation}
            onTool={open}
            {task}
            onMode={setMode}
            hidden={off}
            onDismiss={() => void intent({ type: "dismiss" })}
          />{/key}{/if}
    </RenderBoundary>
  </div>
</TooltipLayer>

{#snippet taskField()}{#if Capture && line}<Capture.Field
      {line}
      {ids}
      closes
      focusKey={`${presentation?.session_id}:${lineFocus}`}
      onclose={() => void intent({ type: "dismiss" })}
      oncommitted={committed}
    />{/if}{/snippet}
{#snippet taskBody()}{#if Capture && line}<Capture.Reading
      {line}
      {ids}
      onclose={() => void intent({ type: "dismiss" })}
      oncommitted={committed}
      onreturn={() => (lineFocus += 1)}
    />{/if}{/snippet}
