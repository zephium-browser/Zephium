<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { Globe02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import { Character } from "$shared/ui/presence";
  import Icon from "$shared/ui/Icon";

  let { onsubmit }: { onsubmit: () => void } = $props();

  // The same switch as Settings → AI: one answer, kept in one place.
  let choice = $derived(preferences.aiEnabled() ? "agents" : "browser");
  const choose = (next: "browser" | "agents") =>
    void preferences.set("ai.enabled", next === "agents" ? "true" : "false");

  const options = [
    { id: "browser", title: m.onb_use_browser, body: m.onb_use_browser_body },
    { id: "agents", title: m.onb_use_agents, body: m.onb_use_agents_body },
  ] as const;

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Enter" || isComposing(event)) return;
    event.preventDefault();
    onsubmit();
  }
</script>

<div class="options" role="radiogroup" aria-label={m.onb_use_options()}>
  {#each options as option, index (option.id)}
    <label class="option" style:--i={index}>
      <input
        type="radio"
        name="onboarding-use"
        value={option.id}
        checked={choice === option.id}
        onchange={() => choose(option.id)}
        onkeydown={keydown}
      />
      <span class="tile" aria-hidden="true"
        >{#if option.id === "agents"}<Character size={18} />{:else}<Icon
            icon={Globe02Icon}
            size={18}
          />{/if}</span
      >
      <span class="title">{option.title()}</span>
      <span class="body">{option.body()}</span>
    </label>
  {/each}
</div>

<style>
  .options {
    display: flex;
    gap: 16px;
  }

  .option {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    box-sizing: border-box;
    inline-size: 300px;
    min-block-size: 168px;
    padding: 18px 18px 20px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-raise);
    cursor: default;
    animation: lift 620ms var(--ease-emphasized) backwards;
    animation-delay: calc(300ms + var(--i) * 50ms);
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  .option:hover {
    background: var(--color-fill-hover);
  }

  .option:active {
    scale: 0.985;
  }

  .option:has(input:checked) {
    background: var(--color-fill-active);
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--color-lit) 75%, transparent);
  }

  .option:has(input:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  /* The radio is the control; the card is how it looks. */
  input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: default;
  }

  .tile {
    display: grid;
    inline-size: 36px;
    block-size: 36px;
    margin-block-end: 10px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    place-items: center;
  }

  .title {
    color: var(--color-text);
    font-size: 15px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }

  .body {
    color: var(--color-muted);
    font-size: 13px;
    line-height: 1.45;
  }

  @keyframes lift {
    from {
      opacity: 0;
      translate: 0 10px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .option {
      animation: none;
      transition: none;
    }
  }
</style>
