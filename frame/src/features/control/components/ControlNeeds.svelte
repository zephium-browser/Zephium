<script lang="ts">
  import type { ControlNeedsSession } from "$domain/control";
  import ConfirmCard from "./ConfirmCard.svelte";
  import PairCard from "./PairCard.svelte";

  let { session }: { session: ControlNeedsSession } = $props();
</script>

{#each session.snapshot?.confirms ?? [] as card (card.id)}
  <ConfirmCard {card} onanswer={(allow) => session.answerConfirm(card.id, allow)} />
{/each}
{#each session.snapshot?.pairs ?? [] as card (card.id)}
  <PairCard {card} onanswer={(answer) => session.answerPair(card.id, answer)} />
{/each}
