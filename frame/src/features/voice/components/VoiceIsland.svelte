<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { VoiceTake } from "$domain/voice";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { raiseChrome } from "$session/chrome-raise";
  import { setVoiceIslandShown } from "$session/voice-island.svelte";
  import { Character } from "$shared/ui/presence";
  import Button from "$shared/ui/Button";
  import { insertWords, voiceTarget } from "../lib/target";
  import { problemLine } from "../lib/problem";

  let {
    elsewhere = false,
    pressed = false,
    column,
    ondone,
    take = new VoiceTake((words) => landed(words)),
  }: {
    /** Another surface (the desk's composer) takes the key while it is in front. */
    elsewhere?: boolean;
    /** Loaded by a press of the key: that press starts the first take. */
    pressed?: boolean;
    /** The content column the island centres under; the window without one. */
    column?: HTMLElement;
    /** The take and its line are over: the island can go. */
    ondone?: () => void;
    take?: VoiceTake;
  } = $props();

  /** A press held at least this long is hold-to-talk; shorter is a tap that toggles. */
  const HOLD_MS = 280;
  const BARS = 9;
  const SHAPE = [0.35, 0.55, 0.8, 0.95, 1, 0.95, 0.8, 0.55, 0.35];

  let target: HTMLElement | null = null;
  let pressedAt = 0;
  let held = $state(false);
  let heard = $state<string | null>(null);
  let copied = $state(false);
  let line = $state<string | null>(null);
  let island = $state<HTMLElement>();
  let bars: HTMLElement[] = $state([]);
  let quiet: ReturnType<typeof setTimeout> | undefined;
  let span = $state<{ start: number; width: number } | null>(null);

  const phase = $derived(take.phase);
  const shown = $derived(
    phase === "starting" || phase === "listening" || phase === "transcribing" || !!heard || !!line,
  );

  function landed(words: string) {
    const into = target;
    target = null;
    if (into && insertWords(into, words)) return;
    // Nowhere to write: the words wait here to be copied.
    heard = words;
    linger(6000);
  }

  function linger(ms: number) {
    clearTimeout(quiet);
    quiet = setTimeout(() => {
      heard = null;
      line = null;
      copied = false;
    }, ms);
  }

  function press() {
    if (take.active) {
      take.stop();
      return;
    }
    clearTimeout(quiet);
    heard = null;
    line = null;
    const bounds = column?.getBoundingClientRect();
    span = bounds ? { start: bounds.left, width: bounds.width } : null;
    target = voiceTarget();
    // Focus comes to the chrome with the field, so the key's release is heard here.
    target?.focus({ preventScroll: true });
    pressedAt = performance.now();
    held = true;
    void take.start();
  }

  // A command heard before the island existed is not a press, unless it loaded the island.
  let heardSeq = untrack(() => ui.uiCommand().seq);
  onMount(() => {
    if (pressed && !elsewhere) press();
  });
  // Up only while it has something to show; nothing listens once it is done.
  let wasShown = false;
  $effect(() => {
    if (shown) wasShown = true;
    else if (wasShown || !untrack(() => take.active)) untrack(() => ondone?.());
  });
  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "work.dictate" || command.seq === heardSeq) return;
    heardSeq = command.seq;
    untrack(() => {
      if (!elsewhere) press();
    });
  });

  $effect(() => {
    if (phase !== "failed") return;
    untrack(() => {
      line = take.problem ? problemLine(take.problem) : m.voice_problem_unavailable();
      take.cancel();
      linger(4000);
    });
  });

  function keyup(event: KeyboardEvent) {
    if (!held || !take.active) return;
    if (event.key !== "Shift" && event.key !== "Meta" && event.key !== "Control") return;
    held = false;
    if (performance.now() - pressedAt >= HOLD_MS) take.stop();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || !shown || event.defaultPrevented) return;
    event.preventDefault();
    take.cancel();
    target = null;
    heard = null;
    line = null;
  }

  $effect(() => {
    if (phase !== "listening") return;
    return take.onLevels((levels) => {
      const level = Math.min(1, (levels.at(-1) ?? 0) / 100);
      bars.forEach((bar, at) => {
        const scale = 0.18 + 0.82 * Math.pow(level * SHAPE[at]!, 0.7);
        bar.style.transform = `scaleY(${scale.toFixed(3)})`;
      });
    });
  });

  // Over a page the chrome rises for the island alone, and lets the page back after.
  $effect(() => {
    setVoiceIslandShown(shown);
    if (!shown) return;
    let live = true;
    void tick().then(() => {
      if (live && island) void raiseChrome(island.getBoundingClientRect(), "tool_panel");
    });
    return () => {
      live = false;
      void raiseChrome(null, "tool_panel");
    };
  });

  async function copy() {
    if (!heard) return;
    try {
      await navigator.clipboard.writeText(heard);
      copied = true;
      linger(1600);
    } catch {
      copied = false;
    }
  }

  onDestroy(() => {
    clearTimeout(quiet);
    setVoiceIslandShown(false);
    take.dispose();
  });
</script>

<svelte:window onkeyup={keyup} onkeydown={keydown} />

{#if shown}
  <div
    class="voice-island-slot"
    style:inset-inline-start={span ? `${span.start}px` : undefined}
    style:inline-size={span ? `${span.width}px` : undefined}
  >
    <div
      class="voice-island"
      bind:this={island}
      role="status"
      aria-live="polite"
      aria-label={m.shell_voice()}
      data-phase={heard ? "heard" : line ? "problem" : phase}
    >
      {#if line}
        <span class="words problem">{line}</span>
      {:else if heard}
        <span class="words heard">{heard}</span>
        <Button size="compact" variant="ghost" onclick={() => void copy()}
          >{copied ? m.voice_island_copied() : m.voice_island_copy()}</Button
        >
      {:else if phase === "transcribing"}
        <Character mood="thinking" size={18} />
        <span class="words">{m.voice_transcribing()}</span>
      {:else}
        <span class="bars" aria-hidden="true">
          {#each Array.from({ length: BARS }, (_, at) => at) as at (at)}
            <span class="bar" bind:this={bars[at]}></span>
          {/each}
        </span>
        <span class="words">{take.partial || m.voice_listening()}</span>
        <span class="hint">{held ? m.voice_island_release() : m.voice_island_again()}</span>
      {/if}
    </div>
  </div>
{/if}

<style>
  .voice-island-slot {
    position: fixed;
    inset-inline: 0;
    inset-block-end: 24px;
    z-index: 55;
    display: flex;
    justify-content: center;
    pointer-events: none;
  }

  .voice-island {
    display: flex;
    align-items: center;
    gap: 12px;
    box-sizing: border-box;
    max-inline-size: min(560px, calc(100vw - 48px));
    min-block-size: 44px;
    padding-inline: 16px 14px;
    border-radius: var(--radius-capsule);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
    color: var(--color-text);
    font-size: var(--text-body);
    pointer-events: auto;
    animation: island-in var(--motion-base) var(--ease-emphasized) both;
  }

  .bars {
    display: flex;
    flex: none;
    align-items: center;
    gap: 3px;
    block-size: 20px;
  }

  .bar {
    inline-size: 3px;
    block-size: 20px;
    border-radius: var(--radius-capsule);
    background: var(--color-text);
    transform: scaleY(0.18);
    transition: transform 90ms linear;
  }

  .words {
    min-inline-size: 0;
    overflow: hidden;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .heard {
    font-weight: 400;
  }

  .problem {
    color: var(--color-muted);
    font-weight: 400;
    white-space: normal;
  }

  .hint {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  @keyframes island-in {
    from {
      opacity: 0;
      translate: 0 8px;
      scale: 0.96;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .voice-island {
      animation: none;
    }

    .bar {
      transition: none;
    }
  }
</style>
