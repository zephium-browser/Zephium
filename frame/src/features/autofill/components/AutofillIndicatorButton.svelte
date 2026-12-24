<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";
  import { CreditCardIcon, Key01Icon } from "@hugeicons/core-free-icons";
  import { autofill } from "../lib/autofill.svelte";

  let indicator = $derived(autofill.indicator());
</script>

{#if indicator}
  <IconButton
    icon={indicator === "payment" ? CreditCardIcon : Key01Icon}
    label={m.autofill_indicator_label()}
    buttonSize={28}
    size={16}
    onclick={() => void autofill.reopenPrompt()}
  />
{/if}
