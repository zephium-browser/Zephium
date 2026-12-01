<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import * as m from "$shared/i18n/messages";
  import { tabs } from "$domain/tabs";
  import { SITES } from "../../lib/catalog";
  import Mark from "$shared/ui/BrandMark";

  let {
    kept,
    onfailed,
  }: {
    kept: ReadonlyMap<string, string>;
    onfailed: (message: string) => void;
  } = $props();

  const pending = new SvelteSet<string>();

  async function toggle(id: string, name: string) {
    if (pending.has(id)) return;
    const removing = kept.has(id);
    pending.add(id);
    const settled = await (removing ? tabs.releaseSite(id) : tabs.keepSite(id)).catch(() => null);
    pending.delete(id);
    if (!settled || settled.outcome === "rejected" || settled.outcome === "failed") {
      onfailed(
        removing
          ? m.onb_essentials_release_failed({ site: name })
          : m.onb_essentials_failed({ site: name }),
      );
    }
  }
</script>

<ul class="apps" aria-label={m.essentials()}>
  {#each SITES as site, index (site.id)}
    {@const on = kept.has(site.id)}
    <li style:--i={index}>
      <button
        type="button"
        class="app"
        aria-pressed={on}
        aria-label={on
          ? m.onb_essentials_remove({ site: site.name })
          : m.onb_essentials_keep({ site: site.name })}
        aria-busy={pending.has(site.id)}
        disabled={pending.has(site.id)}
        onclick={() => void toggle(site.id, site.name)}
      >
        <span class="plate"><Mark mark={site.mark} size={30} /></span>
        <span class="name">{site.name}</span>
      </button>
    </li>
  {/each}
</ul>

<style>
  .apps {
    display: grid;
    grid-template-columns: repeat(4, 64px);
    gap: 22px 16px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    animation: lift 620ms var(--ease-emphasized) backwards;
    animation-delay: calc(240ms + var(--i) * 28ms);
  }

  .app {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-faint);
    font: inherit;
    font-size: 11.5px;
    font-weight: 500;
    cursor: default;
  }

  .plate {
    display: grid;
    place-items: center;
    inline-size: 64px;
    block-size: 64px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    box-shadow: 0 0 0 1px var(--color-border) inset;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  .app:hover .plate {
    background: var(--color-fill-hover);
  }

  .app:active .plate {
    scale: 0.93;
  }

  .app:focus-visible {
    outline: none;
  }

  .app:focus-visible .plate {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .app[aria-pressed="true"] {
    color: var(--color-text);
  }

  .app[aria-pressed="true"] .plate {
    background: var(--color-fill-active);
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--color-lit) 75%, transparent);
  }

  .name {
    white-space: nowrap;
    transition: color var(--motion-fast) var(--ease-out);
  }

  @keyframes lift {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  :global([data-reduce-motion="true"]) li {
    animation: none;
  }

  @media (prefers-reduced-motion: reduce) {
    li {
      animation: none;
    }
  }
</style>
