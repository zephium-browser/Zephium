<script lang="ts">
  import { Tick02Icon } from "@hugeicons/core-free-icons";
  import { blocker } from "$domain/blocker";
  import { defaultBrowser } from "$domain/default-browser";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import * as m from "$shared/i18n/messages";
  import type { InstalledAgentV1 } from "$shared/ipc/bindings";
  import { IS_MAC } from "$shared/platform";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import { names } from "../../lib/agents";
  import { heldFrom, heldParts, NOTHING_HELD } from "../../lib/keys";

  let {
    imported,
    agent,
    launcher,
  }: {
    imported: { from: string; bookmarks: number } | null;
    agent: InstalledAgentV1 | null;
    launcher: string | null;
  } = $props();

  let held = $state.raw(NOTHING_HELD);
  const protection = $derived(blocker.status()?.protection);
  const facts = $derived(
    [
      imported?.bookmarks
        ? m.onb_ready_imported({ count: imported.bookmarks, browser: imported.from })
        : null,
      defaultBrowser.current()?.is_default ? m.onb_ready_default() : null,
      protection === "active" || protection === "pending" ? m.onb_ready_blocking() : null,
      agent ? m.onb_ready_agent({ agent: names[agent]() }) : null,
    ].filter((fact) => fact !== null),
  );
  const shortcuts = $derived([
    [m.onb_key_newtab(), keymap.all().find((entry) => entry.id === "tab.new")?.accelerator],
    [m.onb_key_agent(), "CmdOrCtrl+Enter"],
    [m.onb_key_launcher(), launcher],
  ] as const);
</script>

<svelte:window
  onkeydown={(event) => (held = heldFrom(event, held))}
  onkeyup={(event) => (held = heldFrom(event, held))}
  onblur={() => (held = NOTHING_HELD)}
/>

<div class="ready">
  {#if facts.length}
    <ul class="facts">
      {#each facts as fact (fact)}
        <li><Icon icon={Tick02Icon} size={16} />{fact}</li>
      {/each}
    </ul>
  {/if}
  <p>{m.onb_keys_title()}</p>
  <ul class="shortcuts">
    {#each shortcuts as [label, accelerator] (label)}
      {#if accelerator}
        {@const keys = acceleratorKeys(accelerator, IS_MAC)}
        {@const lit = heldParts(accelerator, held, IS_MAC)}
        <li>
          {label}
          <span class="keys">
            {#each keys as key, index (index)}
              <span class:lit={lit[index]}><KeyHint keys={[key]} /></span>
            {/each}
          </span>
        </li>
      {/if}
    {/each}
  </ul>
</div>

<style>
  .ready {
    inline-size: 420px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 15px;
    line-height: 22px;
  }

  .facts li {
    min-block-size: 32px;
  }

  .facts :global(svg) {
    color: var(--color-success);
  }

  p {
    margin: 0 0 6px;
    color: var(--color-muted);
    font-size: 12px;
    font-weight: 600;
  }

  .facts + p {
    margin-block-start: 24px;
  }

  .shortcuts li {
    justify-content: space-between;
    min-block-size: 36px;
  }

  .keys {
    display: flex;
    gap: 3px;
  }

  .lit :global(kbd) {
    background: var(--color-fill-strong);
    color: var(--color-text);
  }
</style>
