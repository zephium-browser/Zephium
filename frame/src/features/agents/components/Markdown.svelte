<script lang="ts">
  import { commands } from "$shared/ipc/bindings";
  import { settle } from "$domain/operations";
  import * as m from "$shared/i18n/messages";
  import Markdown from "$shared/ui/Markdown";

  let { text, streaming = false }: { text: string; streaming?: boolean } = $props();
  let navigationFailed = $state(false);

  async function open(event: MouseEvent, href: string) {
    event.preventDefault();
    const result = await settle(commands.browserOpenUrl(href, true));
    navigationFailed = result.outcome !== "applied" && result.outcome !== "no_op";
  }
</script>

<Markdown {text} {streaming} onopenlink={open}>
  {#if navigationFailed}<p role="status">{m.agent_link_failed()}</p>{/if}
</Markdown>
