<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { ControlConfirmV1, ControlUiErrorV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import PromptCard from "./PromptCard.svelte";

  let {
    card,
    onanswer,
  }: {
    card: ControlConfirmV1;
    onanswer: (allow: boolean) => Promise<ControlUiErrorV1 | null>;
  } = $props();
  let busy = $state<boolean | null>(null);
  let failed = $state(false);

  async function answer(allow: boolean) {
    if (busy !== null) return;
    busy = allow;
    failed = false;
    const error = await onanswer(allow);
    if (error) busy = null;
    failed = error !== null && error !== "expired" && error !== "not_found";
  }
</script>

<PromptCard title={card.action_label} source={card.client_label} detail={card.detail} {failed}>
  <Button
    variant="ghost"
    size="compact"
    disabled={busy !== null}
    onclick={() => void answer(false)}
  >
    {m.control_deny()}
  </Button>
  <Button
    variant={card.danger ? "danger" : "primary"}
    size="compact"
    disabled={busy !== null}
    onclick={() => void answer(true)}
  >
    {m.control_allow()}
  </Button>
</PromptCard>
