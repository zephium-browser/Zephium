<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onMount, tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { raiseChrome } from "$session/chrome-raise";
  import Button from "$shared/ui/Button";
  import mapLight from "../pictures/map-light.jpg";
  import mapDark from "../pictures/map-dark.jpg";
  import agentsLight from "../pictures/agents-light.jpg";
  import agentsDark from "../pictures/agents-dark.jpg";
  import automationsLight from "../pictures/automations-light.jpg";
  import automationsDark from "../pictures/automations-dark.jpg";
  import * as notices from "../lib/notices.svelte";

  let {
    onshow,
    onsimple,
  }: {
    /** Opens a desk with its field ready. */
    onshow: () => void;
    /** Turns the agents and the system off: the browser alone. */
    onsimple: () => void;
  } = $props();

  const pictures = [
    {
      light: mapLight,
      dark: mapDark,
      title: m.whats_new_map_title,
      detail: m.whats_new_map_detail,
    },
    {
      light: agentsLight,
      dark: agentsDark,
      title: m.whats_new_agents_title,
      detail: m.whats_new_agents_detail,
    },
    {
      light: automationsLight,
      dark: automationsDark,
      title: m.whats_new_system_title,
      detail: m.whats_new_system_detail,
    },
  ];

  let primary = $state<HTMLButtonElement>();
  let scrim = $state<HTMLElement>();
  let leaving = false;
  // The sheet is the one thing on screen: over a page, the chrome rises for it.
  onMount(() => {
    void tick().then(() => {
      if (scrim) void raiseChrome(scrim.getBoundingClientRect(), "sheet");
      primary?.focus({ preventScroll: true });
    });
    return () => void raiseChrome(null, "sheet");
  });

  function close(then?: () => void) {
    if (leaving) return;
    leaving = true;
    notices.acknowledgeUpdate();
    then?.();
  }

  function keys(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || isComposing(event)) return;
    event.preventDefault();
    close();
  }
</script>

<svelte:window onkeydown={keys} />

<div class="whats-new-scrim" bind:this={scrim} role="presentation">
  <div
    class="whats-new"
    role="dialog"
    aria-modal="true"
    aria-labelledby="whats-new-title"
    aria-describedby="whats-new-lead"
  >
    <h2 id="whats-new-title">{m.whats_new_title()}</h2>
    <p id="whats-new-lead" class="lead">{m.whats_new_lead()}</p>
    <ul class="pictures" role="list">
      {#each pictures as picture, index (index)}
        <li style:--step={index}>
          <span class="frame">
            <img class="shot light" src={picture.light} alt="" decoding="async" />
            <img class="shot dark" src={picture.dark} alt="" decoding="async" />
          </span>
          <h3>{picture.title()}</h3>
          <p>{picture.detail()}</p>
        </li>
      {/each}
    </ul>
    <div class="actions">
      <Button variant="ghost" onclick={() => close(onsimple)}>{m.whats_new_simple()}</Button>
      <Button variant="primary" bind:ref={primary} onclick={() => close(onshow)}
        >{m.whats_new_show()}</Button
      >
    </div>
  </div>
</div>

<style>
  .whats-new-scrim {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    padding: 24px;
    background: var(--scrim);
    place-items: center;
    animation: scrim-in var(--motion-page) var(--ease-out) both;
  }

  .whats-new {
    box-sizing: border-box;
    inline-size: min(820px, 100%);
    max-block-size: 100%;
    overflow: auto;
    padding: 32px 32px 24px;
    border-radius: var(--radius-panel);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
    color: var(--color-text);
    animation: sheet-in var(--motion-page) var(--ease-emphasized) both;
  }

  h2 {
    margin: 0;
    font-size: var(--text-title);
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 1.2;
  }

  .lead {
    margin: 8px 0 0;
    color: var(--color-muted);
    font-size: var(--text-body);
    line-height: 1.5;
  }

  .pictures {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 20px;
    margin: 28px 0 0;
    padding: 0;
    list-style: none;
  }

  .pictures li {
    min-inline-size: 0;
    animation: picture-in var(--motion-page) var(--ease-emphasized) both;
    animation-delay: calc(80ms + var(--step) * 40ms);
  }

  .frame {
    display: block;
    overflow: hidden;
    aspect-ratio: 16 / 10;
    border-radius: var(--radius-row);
    background: var(--color-tile);
    box-shadow: 0 0 0 0.5px var(--color-border);
  }

  .shot {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    object-position: left top;
  }

  /* The window's own theme picks the picture, as BrandMark picks its art. */
  :global(:root:not([data-theme="light"])) .shot.light,
  :global(:root[data-theme="light"]) .shot.dark {
    display: none;
  }

  h3 {
    margin: 12px 0 0;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 1.35;
  }

  .pictures p {
    margin: 4px 0 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.45;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-block-start: 28px;
  }

  @keyframes scrim-in {
    from {
      opacity: 0;
    }
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      scale: 0.97;
    }
  }

  @keyframes picture-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @media (width <= 720px) {
    .pictures {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .whats-new-scrim,
    .whats-new,
    .pictures li {
      animation: none;
    }
  }
</style>
