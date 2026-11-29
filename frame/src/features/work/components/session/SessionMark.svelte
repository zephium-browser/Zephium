<script lang="ts">
  import type { SessionAgent } from "$domain/sessions";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Character } from "$shared/ui/presence";
  let { agent, lit = false }: { agent: SessionAgent; lit?: boolean } = $props();
  const providers = {
    claude_code: "anthropic",
    codex: "open_ai",
    gemini: "google",
    acp: "compatible",
  } as const;
</script>

<span class="disc"
  >{#if agent === "zephium"}<Character size={18} />{:else}<ProviderMark
      provider={providers[agent]}
      size={14}
    />{/if}{#if lit}<i></i>{/if}</span
>

<style>
  .disc {
    position: relative;
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--color-product-plate);
    color: var(--color-product-ink);
  }

  i {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--color-state-running);
  }
</style>
