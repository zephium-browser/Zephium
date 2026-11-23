<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import type { SidebarEntry } from "../lib/sidebar-model";

  let {
    entries,
    onSelect,
  }: {
    entries: readonly SidebarEntry[];
    onSelect: (id: string) => void;
  } = $props();

  /** An empty desk offers at most this many; the rest stay on the left side. */
  const MOST = 10;
  let apps = $derived(
    entries.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])).slice(0, MOST),
  );
</script>

<!-- On an empty desk, the apps a person keeps: one press away from the field. -->
{#if apps.length}<ul class="kept-apps" aria-label={m.desk_kept_apps()}>
    {#each apps as app (app.id)}
      <li>
        <button type="button" onclick={() => onSelect(app.id)}>
          <span class="plate"
            ><FavIcon
              image={favicons.image(app.icon)}
              tone={favicons.tone(app.icon)}
              size={22}
            /></span
          >
          <span class="name" dir="auto">{app.title || m.untitled_tab()}</span>
        </button>
      </li>
    {/each}
  </ul>{/if}

<style>
  .kept-apps {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
    max-inline-size: 640px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    inline-size: 76px;
    padding: 8px 4px 6px;
    border: 0;
    border-radius: var(--radius-card);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  button:hover {
    background: var(--color-fill);
    color: var(--color-text);
  }

  /* An object resting on the ground: its own surface and a soft shadow, no edge. */
  .plate {
    display: grid;
    place-items: center;
    inline-size: 44px;
    block-size: 44px;
    border-radius: var(--radius-control-large);
    background: var(--object-surface);
    box-shadow: var(--shadow-object);
    transition: scale var(--motion-fast) var(--ease-press);
  }

  button:active .plate {
    scale: 0.96;
  }

  .name {
    inline-size: 100%;
    overflow: hidden;
    text-align: center;
    font-size: var(--text-caption);
    line-height: 14px;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .name:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  @media (prefers-reduced-motion: reduce) {
    button,
    .plate {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .plate {
      border: 1px solid CanvasText;
    }
  }
</style>
