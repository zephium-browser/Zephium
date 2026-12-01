<script lang="ts">
  import { onMount, tick } from "svelte";
  import { Globe02Icon, Search01Icon, Shield01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { IS_WINDOWS } from "$shared/platform";
  import { blocker } from "$domain/blocker";
  import { defaultBrowser } from "$domain/default-browser";
  import { preferences } from "$domain/preferences";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import Switch from "$shared/ui/Switch";

  const engines = [
    { value: "google", label: "Google" },
    { value: "duckduckgo", label: "DuckDuckGo" },
    { value: "bing", label: "Bing" },
    { value: "brave", label: "Brave" },
  ];
  const status = $derived(defaultBrowser.current());
  const protection = $derived(blocker.status());
  let requested = $state(false);
  let pending = $state(false);
  let switchHost: HTMLDivElement;

  onMount(() => {
    void defaultBrowser.refresh();
    void blocker.init();
  });

  async function makeDefault() {
    await defaultBrowser.request();
    requested = true;
  }

  async function setBlocking(enabled: boolean) {
    if (pending) return;
    const focused = switchHost.contains(document.activeElement);
    pending = true;
    try {
      await blocker.setEnabled(enabled);
    } finally {
      pending = false;
      const active = document.activeElement;
      await tick();
      if (focused && active === document.body && active === document.activeElement) {
        switchHost.querySelector("button")?.focus();
      }
    }
  }
</script>

<svelte:window
  onfocus={() => {
    if (IS_WINDOWS && !defaultBrowser.pending()) void defaultBrowser.refresh();
  }}
/>

<div class="basics">
  <div class="row">
    <span class="disc"><Icon icon={Globe02Icon} size={18} /></span>
    <div class="copy">
      <strong>{m.onb_default_title()}</strong>
      <span
        >{IS_WINDOWS && requested && status && !status.is_default
          ? m.onb_default_windows()
          : m.onb_default_body()}</span
      >
    </div>
    {#if status?.is_default}
      <span class="done"><Icon icon={Tick02Icon} size={16} />{m.onb_default_done()}</span>
    {:else if status?.can_request}
      <Button
        variant="secondary"
        size="compact"
        pending={defaultBrowser.pending()}
        onclick={makeDefault}
      >
        {m.onb_default_action()}
      </Button>
    {:else if status}
      <span class="unavailable">{m.onb_default_unavailable()}</span>
    {/if}
  </div>
  <div class="row">
    <span class="disc"><Icon icon={Shield01Icon} size={18} /></span>
    <div class="copy">
      <strong>{m.onb_blocker_title()}</strong>
      <span>{m.onb_blocker_body()}</span>
    </div>
    <div bind:this={switchHost} aria-busy={pending}>
      {#if protection?.protection === "unavailable"}
        <span class="unavailable">{m.onb_blocker_unavailable()}</span>
      {:else if protection}
        {#key pending}
          <Switch
            label={m.onb_blocker_title()}
            labelHidden
            checked={protection.desired_enabled === true}
            disabled={pending}
            onchange={(checked) => void setBlocking(checked)}
          />
        {/key}
      {/if}
    </div>
  </div>
  <div class="row">
    <span class="disc"><Icon icon={Search01Icon} size={18} /></span>
    <div class="copy"><strong>{m.onb_search_with()}</strong></div>
    <SegmentedControl
      label={m.onb_search_with()}
      size="compact"
      options={engines}
      value={preferences.value("search.engine")}
      onchange={(value) => void preferences.set("search.engine", value)}
    />
  </div>
</div>

<style>
  .basics {
    inline-size: 440px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-block-size: 56px;
  }

  .row + .row {
    border-block-start: 1px solid var(--color-border);
  }

  .disc {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .copy {
    display: grid;
    flex: 1;
  }

  strong {
    font-size: 15px;
    font-weight: 600;
    line-height: 20px;
  }

  .copy span,
  .unavailable,
  .done {
    color: var(--color-muted);
    font-size: 13px;
    line-height: 18px;
  }

  .unavailable {
    max-inline-size: 14ch;
    color: var(--color-faint);
    text-align: end;
  }

  .done {
    display: flex;
    align-items: center;
    gap: 5px;
    max-inline-size: 17ch;
    color: var(--color-text);
    font-weight: 600;
  }

  .done :global(svg) {
    flex: none;
    color: var(--color-success);
  }
</style>
