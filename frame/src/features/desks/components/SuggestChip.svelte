<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { deskLabel } from "$domain/desks";
  import { deskSuggest } from "../lib/suggest.svelte";

  let now = $state(Date.now());
  $effect(() => {
    const clock = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(clock);
  });
  const found = $derived(deskSuggest.current(now));
</script>

{#if found}<div class="suggest" role="status">
    <p dir="auto">
      {deskSuggest.trouble ?? m.desks_suggest({ name: deskLabel(found.desk) })}
    </p>
    <Button
      variant="quiet"
      size="compact"
      pending={deskSuggest.working}
      onclick={() => void deskSuggest.move(found)}>{m.desks_suggest_move()}</Button
    ><Button variant="ghost" size="compact" onclick={() => deskSuggest.notNow(found)}
      >{m.desks_suggest_not_now()}</Button
    >
  </div>{/if}

<style>
  .suggest {
    display: flex;
    align-items: center;
    gap: 4px;
    max-inline-size: 100%;
    padding-block: 4px;
    padding-inline: 12px 4px;
    border-radius: var(--radius-control-large);
    background: var(--color-raised);
    box-shadow: var(--shadow-float);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    animation: suggest-in var(--motion-base) var(--ease-emphasized);
  }

  p {
    min-inline-size: 0;
    margin: 0;
    margin-inline-end: 6px;
    overflow: hidden;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes suggest-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .suggest {
      animation: none;
    }
  }
</style>
