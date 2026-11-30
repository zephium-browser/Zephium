<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { accountFoot, accountSession } from "$domain/account";
  import {
    CheckListIcon,
    Clock01Icon,
    Settings01Icon,
    Shield01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import { preferences } from "$domain/preferences";
  import { newTabImage, imageFailed } from "$session/newtab-background.svelte";
  import { ProjectsSession } from "$domain/tasks";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { dateLine, namedGreeting } from "../lib/greeting";
  import { clockFace, clockFormat, dayDate, dayKey, focusSpan, observeClock } from "../lib/clock";
  import { readSystemClock, systemHour24 } from "../lib/system-clock.svelte";
  import { focus, localDay } from "$domain/time";
  import { groundPath, notchWidth } from "../lib/ground";
  import { layout, type Box } from "../lib/layout";
  import { WORDMARK } from "$shared/lib/wordmark";
  import { IS_WINDOWS } from "$shared/platform";
  import NewTabAccount from "./NewTabAccount.svelte";

  let {
    search,
    oncustomize,
    onaccount,
    ontasks,
    ontime,
    away = false,
  }: {
    /** The field that hangs in the notch. */
    search: Snippet;
    /** Another field stands over the window, so this one steps back. */
    away?: boolean;
    /** Opens this page's settings. */
    oncustomize?: () => void;
    /** Opens the account in Settings, or straight onto buying credits. */
    onaccount?: (intent: "account" | "credits") => void;
    /** Opens Tasks. */
    ontasks?: () => void;
    /** Opens Time. */
    ontime?: () => void;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let fieldHeight = $state(0);
  let now = $state(new Date());
  let blocked = $state<number | null>(null);
  let focusedBefore = $state(0);

  let incognito = $derived(tabs.profile()?.kind === "incognito");
  const account = accountFoot({ private: () => incognito });
  let showAccount = $derived(!!onaccount && account.available);
  let signInWidth = $state(0);
  let nameWidth = $state(0);
  // The name beside the picture only where the page is wide enough to spare it.
  let named = $derived(width >= 1100);
  let profile = $derived(tabs.profile()?.id ?? null);
  let picture = $derived(newTabImage());
  let background = $derived.by(() => {
    const selected = picture;
    return selected
      ? import("./CustomBackground.svelte").catch(() => {
          imageFailed(selected.key);
          return null;
        })
      : null;
  });
  // The small name is the window's own; it stays off a picture the person chose.
  let showWordmark = $derived(
    picture === null && preferences.value("ui.newtab-wordmark") !== "false",
  );
  let showTrackers = $derived(preferences.value("ui.newtab-trackers") !== "false");
  let showClock = $derived(preferences.value("ui.newtab-clock") === "true");
  let showDue = $derived(
    !incognito && preferences.enabled("tasks") && preferences.value("ui.newtab-tasks") === "true",
  );
  let showFocus = $derived(
    preferences.enabled("time") && preferences.value("ui.newtab-focus") !== "false",
  );
  let today = $derived(dayKey(now));

  let greeting = $derived(
    !incognito && preferences.value("ui.newtab-greeting") === "true"
      ? namedGreeting(now, tabs.profile()?.name)
      : null,
  );
  let line = $derived(showClock ? dateLine(dayDate(now), greeting) : greeting);
  let clockSetting = $derived(clockFormat(preferences.value("ui.newtab-clock-format")));
  let face = $derived(clockFace(now, clockSetting, undefined, systemHour24()));
  // The system's own setting is read when the page opens and when the window
  // comes back, which is where a change made in System Settings arrives.
  $effect(() => {
    if (!showClock || clockSetting !== "system") return;
    void readSystemClock();
    const reread = () => void readSystemClock();
    window.addEventListener("focus", reread);
    return () => window.removeEventListener("focus", reread);
  });
  const number = new Intl.NumberFormat();
  let running = $derived(focus.session());
  let focusMinutes = $derived(
    (focusedBefore + (running === null ? 0 : focus.focusedSeconds(running, now.getTime()))) / 60,
  );
  let focusGoalMinutes = $derived(Number(preferences.value("focus.goal")) || 120);
  let focusShare = $derived(
    focusGoalMinutes > 0 ? Math.min(1, Math.max(0, focusMinutes / focusGoalMinutes)) : 0,
  );

  // Private windows show no figures. Each requested figure closes up beside
  // its neighbours; hidden figures do not read their counters.
  let figures = $derived(
    incognito
      ? []
      : [
          ...(showTrackers ? ["trackers"] : []),
          ...(showFocus ? ["focus"] : []),
          ...(showDue ? ["due"] : []),
        ],
  );

  // Read when the page opens and with the minute's redraw while it shows, so
  // it keeps up with browsing in other tabs without a timer of its own.
  $effect(() => {
    const owner = profile;
    void now;
    if (!owner || incognito || !showTrackers) {
      blocked = null;
      return;
    }
    let live = true;
    void commands.blockerStats(owner).then(
      (result) => {
        if (live) blocked = result.status === "ok" ? result.data.today : null;
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  // Focus finished earlier today; a running session adds to it live.
  $effect(() => {
    const owner = profile;
    const day = localDay(now);
    void running?.rounds;
    if (!owner || incognito || !showFocus) {
      focusedBefore = 0;
      return;
    }
    let live = true;
    void commands.timeCall(owner, { kind: "focus_days", from_day: day, days: 1 }).then(
      (result) => {
        if (live && result.kind === "focus_days") focusedBefore = result.days[0]?.seconds ?? 0;
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  let controls = $derived([
    ...(showAccount
      ? [account.signedIn ? (nameWidth > 0 ? nameWidth + 48 : 32) : Math.max(32, signInWidth)]
      : []),
    ...(oncustomize ? [28] : []),
  ]);
  let page = $derived(
    layout(width, height, {
      controls,
      clock: showClock,
      line: line !== null,
      wordmark: showWordmark,
      field: fieldHeight,
    }),
  );
  const at = ({ x, y, w, h }: Box) => `left:${x}px;top:${y}px;width:${w}px;height:${h}px`;

  // On Windows the window's controls come down into the page's top corner on
  // hover; the account and settings step down out of their way meanwhile, with
  // the same timing, and back up as they go.
  let caption = $state({ height: 0, duration: 0 });
  $effect(() => {
    if (!IS_WINDOWS) return;
    const moved = (event: Event) => {
      const detail = (event as CustomEvent<{ shown?: boolean; height?: number; duration?: number }>)
        .detail;
      if (typeof detail?.shown !== "boolean") return;
      caption = {
        height: detail.shown ? Math.max(0, Number(detail.height) || 0) : 0,
        duration: Math.max(0, Number(detail.duration) || 0),
      };
    };
    window.addEventListener("zephium:caption", moved);
    void commands.captionReplay().catch(() => {});
    return () => window.removeEventListener("zephium:caption", moved);
  });
  // The caption paints its buttons 3px inside its band: the controls stop
  // just under them, not under the band, so they step down only as far as
  // they have to.
  const CAPTION_TUCK = 1;
  const stepDown = (box: Box) =>
    caption.height > 0 ? Math.max(0, caption.height - CAPTION_TUCK - box.y) : 0;

  let ground = $derived(groundPath(width, height, page.notch));
  let fieldWidth = $derived(notchWidth(width, page.notch));
  const letters = (w: number) =>
    `scale(${w / WORDMARK.width}) ` +
    `translate(${-WORDMARK.x} ${-WORDMARK.y}) scale(${WORDMARK.scaleX} ${WORDMARK.scaleY})`;

  // What is due today, overdue included, kept current while the page shows it:
  // Rust's overview, read once and again whenever this profile's tasks change.
  let overview = $state.raw<ProjectsSession | null>(null);
  $effect(() => {
    const owner = profile;
    if (!owner || !showDue) {
      overview = null;
      return;
    }
    return untrack(() => {
      const current = new ProjectsSession(owner, () => today);
      overview = current;
      void current.start();
      return () => current.dispose();
    });
  });
  let countedDay = untrack(() => today);
  $effect(() => {
    const day = today;
    if (day === countedDay) return;
    countedDay = day;
    untrack(() => void overview?.refresh());
  });
  // Rust counts the day itself and what is overdue apart.
  let due = $derived.by(() => {
    const counts = overview?.counts;
    return counts
      ? { today: counts.today + counts.overdue, overdue: counts.overdue }
      : { today: 0, overdue: 0 };
  });

  onMount(() => {
    void accountSession.retain();
    return () => accountSession.release();
  });

  $effect(() =>
    observeClock(showClock || (showFocus && running?.phase === "focus"), (value) => (now = value)),
  );
</script>

<!--
  Drawn by the chrome, so a new tab costs no WebView and shows no paint flash.
  The page is a flat ground cut by the notch the field hangs in, where the
  window's own material reaches down; the time stands on the ground, and
  nothing is drawn that is not read.
-->
<section
  class="newtab"
  class:custom={picture !== null}
  class:plain={picture === null}
  aria-label={m.new_tab()}
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  {#if ground}<div class="page" aria-hidden="true" style:clip-path={`path(evenodd, "${ground}")`}>
      {#if picture && width > 0 && height > 0}
        {#key picture.key}
          {@const selected = picture}
          {#await background then loaded}
            {#if loaded}<loaded.default
                profile={picture.profile}
                digest={picture.digest}
                {width}
                {height}
                dim={preferences.value("ui.newtab-dim") === "true"}
                onfailure={() => {
                  imageFailed(selected.key);
                }}
              />{/if}
          {/await}
        {/key}
      {/if}
    </div>{/if}

  {#if page.mark}<svg class="mark" role="img" aria-label="Zephium" style={at(page.mark)}>
      <path d={WORDMARK.d} transform={letters(page.mark.w)} />
    </svg>{/if}

  <!-- The band the field hangs in is the window's title bar: beside the
       field, it moves the window. -->
  <div
    class="drag"
    data-tauri-drag-region
    aria-hidden="true"
    style:height={`${page.notch.height}px`}
  ></div>

  <div class="field" data-away={away || undefined} inert={away} style:width={`${fieldWidth}px`}>
    <div class="row" bind:clientHeight={fieldHeight}>{@render search()}</div>
  </div>

  {#if page.time}
    <time
      class="time"
      datetime={now.toISOString()}
      style:top={`${page.time.y}px`}
      style:font-size={`${page.time.size}px`}
      >{#if face.period !== null && face.periodLeading}<span class="period"
          >{`${face.period} `}</span
        >{/if}{face.time}{#if face.period !== null && !face.periodLeading}<span class="period"
          >{` ${face.period}`}</span
        >{/if}</time
    >
  {/if}
  {#if page.line !== null}<p class="line" style:top={`${page.line}px`}>{line}</p>{/if}

  {#if showAccount && onaccount && page.controls[0]}
    <div
      class="control"
      style={at(page.controls[0])}
      style:translate={`0 ${stepDown(page.controls[0])}px`}
      style:transition-duration={`${caption.duration}ms`}
    >
      <NewTabAccount {account} {onaccount} {named} bind:signInWidth bind:nameWidth />
    </div>
  {/if}
  {#if oncustomize && page.controls.at(-1)}
    <div
      class="control"
      style={at(page.controls.at(-1)!)}
      style:translate={`0 ${stepDown(page.controls.at(-1)!)}px`}
      style:transition-duration={`${caption.duration}ms`}
    >
      <IconButton
        icon={Settings01Icon}
        label={m.settings_customize_newtab()}
        shape="circle"
        size={16}
        buttonSize={28}
        onclick={oncustomize}
      />
    </div>
  {/if}

  <!-- A private window has no figures; what it promises stands in their place. -->
  {#if incognito}
    <p class="note">{m.ntp_private()}</p>
  {:else if figures.length}
    <div class="figures">
      {#each figures as figure (figure)}
        {#if figure === "trackers"}
          <div class="figure">
            <Icon icon={Shield01Icon} size={14} /><span class="name"
              >{m.ntp_trackers_blocked()}</span
            ><span class="value">{number.format(blocked ?? 0)}</span>
          </div>
        {:else if figure === "focus"}
          <button type="button" class="figure" onclick={ontime}>
            <Icon icon={Clock01Icon} size={14} /><span class="name">{m.ntp_focused()}</span><span
              class="value">{focusSpan(focusMinutes)}</span
            ><span
              class="meter"
              role="meter"
              aria-label={m.ntp_focus_goal({ goal: focusSpan(focusGoalMinutes) })}
              aria-valuemin={0}
              aria-valuemax={focusGoalMinutes}
              aria-valuenow={Math.min(focusMinutes, focusGoalMinutes)}
              ><span class="fill" style:transform={`scaleX(${focusShare})`}></span></span
            >
          </button>
        {:else}
          <button type="button" class="figure" onclick={ontasks}>
            <Icon icon={CheckListIcon} size={14} /><span class="name">{m.ntp_due_today()}</span
            ><span class="value">{due.today}</span><span class="foot" class:late={due.overdue > 0}
              >{due.overdue > 0
                ? m.ntp_overdue({ count: due.overdue })
                : m.ntp_nothing_overdue()}</span
            >
          </button>
        {/if}
      {/each}
    </div>
  {/if}
</section>

<style>
  /* Whatever the page leaves open is the window: the chrome's own colour on
     an opaque window, its material where it has one. Everything is placed in
     the page's physical pixels, which do not mirror in a right-to-left page. */
  .newtab {
    /* The field's list is a solid raised panel here, as on the desk. */
    --sky-card: transparent;
    --sky-card-edge: transparent;
    --sky-card-rim: transparent;

    position: relative;
    block-size: 100%;
    overflow: hidden;
    background: var(--color-chrome);
    isolation: isolate;
    container: newtab / inline-size;
  }

  :global(:root:not([data-material="none"])[data-material]) .newtab {
    background: transparent;
  }

  .page {
    position: absolute;
    inset: 0;
    background: var(--color-page);
  }

  .mark {
    position: absolute;
    overflow: visible;
    fill: var(--color-faint);
    pointer-events: none;
  }

  .drag {
    position: absolute;
    z-index: 1;
    inset-block-start: 0;
    inset-inline: 0;
  }

  /* The field fills the notch, which grows down with its lines. */
  .field {
    position: absolute;
    z-index: 2;
    inset-block-start: 0;
    inset-inline: 0;
    display: flex;
    margin-inline: auto;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      transform var(--motion-fast) var(--ease-out);
  }

  /* While the launcher's own line is open over the window, this field steps
     back: one field on screen at a time. */
  .field[data-away] {
    opacity: 0;
    transform: translateY(-4px);
  }

  @media (prefers-reduced-motion: reduce) {
    .field {
      transition: none;
    }

    .field[data-away] {
      transform: none;
    }
  }

  .row {
    position: relative;
    flex: 1;
    min-inline-size: 0;
    min-block-size: 52px;
  }

  .time,
  .line {
    position: absolute;
    inset-inline: 0;
    margin: 0 auto;
    text-align: center;
    pointer-events: none;
    transition: opacity var(--motion-base) var(--ease-out);
    animation: arrive var(--motion-base) var(--ease-out) backwards;
  }

  .time {
    display: block;
    color: var(--color-text);
    font-weight: 500;
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.01em;
  }

  .period {
    font-size: 0.42em;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: var(--color-muted);
  }

  .line {
    color: var(--color-muted);
    font-size: var(--text-body);
    line-height: 18px;
  }

  /* Open results take the page to themselves: the time steps back under
     them, and returns as soon as they close. */
  .newtab:has(:global(.dock[data-open="true"])) :is(.time, .line) {
    opacity: 0;
  }

  .control {
    position: absolute;
    z-index: 1;
    transition-property: translate;
    transition-timing-function: var(--ease-emphasized);
    display: grid;
    place-items: center;
    color: var(--color-text);
  }

  .note {
    position: absolute;
    inset-inline: 0;
    inset-block-end: 28px;
    margin: 0 auto;
    padding-inline: 24px;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 1.5;
    text-align: center;
  }

  /* The day's figures: quiet capsules along the foot, each read as one line;
     a narrow page wraps them onto a second row. */
  .figures {
    position: absolute;
    inset-inline: 0;
    inset-block-end: 24px;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    padding-inline: 24px;
  }

  .figure {
    display: flex;
    align-items: center;
    gap: 7px;
    block-size: 34px;
    padding: 0 14px 0 12px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--figure-surface, var(--color-surface));
    color: var(--color-label-secondary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    animation: arrive var(--motion-page) var(--ease-emphasized) 80ms backwards;
  }

  .figure :global(svg) {
    flex: none;
    color: var(--color-faint);
  }

  button.figure {
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-slow) var(--ease-smooth);
  }

  button.figure:hover {
    background: color-mix(
      in srgb,
      var(--color-text) 9%,
      var(--figure-surface, var(--color-surface))
    );
  }

  button.figure:active {
    scale: 0.97;
    transition-duration: var(--motion-fast);
  }

  button.figure:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .value {
    color: var(--color-text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .foot {
    color: var(--color-label-secondary);
  }

  .foot.late {
    color: var(--color-danger);
  }

  /* The day's progress toward the aim. */
  .meter {
    position: relative;
    flex: none;
    inline-size: 28px;
    block-size: 3px;
    margin-inline-start: 2px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-strong);
  }

  .fill {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--color-text);
    transform-origin: left center;
  }

  /* A picture the person chose: the type over it keeps a close shade, and the
     figures a wash rather than a live blur, at no GPU cost. */
  .custom :is(.time, .line) {
    color: var(--newtab-image-ink);
    text-shadow:
      0 0 1px var(--newtab-image-dim),
      0 1px 5px var(--newtab-image-dim),
      0 1px 18px var(--newtab-image-dim);
  }

  .custom .period {
    color: inherit;
  }

  .custom .control {
    color: var(--newtab-image-ink);
  }

  .custom .control :global(:is(.ntp-account, .sign-in, .icon-button)) {
    --color-text: var(--newtab-image-ink);
    --color-muted: var(--newtab-image-ink);
    --color-label-secondary: var(--newtab-image-ink);
  }

  :global(:root:not([data-material="none"])[data-material]) .newtab.custom {
    --figure-surface: color-mix(in srgb, var(--color-surface) 92%, transparent);
  }

  @keyframes arrive {
    from {
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .figure,
    button.figure:hover {
      background: Canvas;
      color: CanvasText;
    }

    .mark {
      fill: CanvasText;
    }

    .time,
    .line {
      color: CanvasText;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .figure,
    .time,
    .line {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.figure, .time, .line) {
    animation: none;
  }
</style>
