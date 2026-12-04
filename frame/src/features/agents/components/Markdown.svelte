<script lang="ts">
  import { commands } from "$shared/ipc/bindings";
  import { settle } from "$domain/operations";
  import * as m from "$shared/i18n/messages";
  import Markdown from "$shared/ui/Markdown";
  import CodeFence from "./CodeFence.svelte";

  let { text, streaming = false }: { text: string; streaming?: boolean } = $props();
  let navigationFailed = $state(false);

  async function open(event: MouseEvent, href: string) {
    event.preventDefault();
    const result = await settle(commands.browserOpenUrl(href, true));
    navigationFailed = result.outcome !== "applied" && result.outcome !== "no_op";
  }
</script>

{#snippet fence({ text, lang }: { text: string; lang: string })}<CodeFence
    {text}
    {lang}
  />{/snippet}

<div class="prose">
  <Markdown {text} {streaming} onopenlink={open} code={fence}>
    {#if navigationFailed}<p role="status">{m.agent_link_failed()}</p>{/if}
  </Markdown>
</div>

<style>
  .prose {
    min-inline-size: 0;
    font-size: var(--text-reading);
    line-height: 1.6;
  }

  .prose :global(.markdown) {
    gap: 10px;
  }

  .prose :global(.markdown :not(pre) > code) {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--color-fill);
    font-size: 0.86em;
  }

  .prose :global(.markdown li + li) {
    margin-block-start: 4px;
  }
</style>
