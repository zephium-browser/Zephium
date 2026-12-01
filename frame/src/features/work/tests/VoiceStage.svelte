<script lang="ts">
  import { untrack, tick } from "svelte";
  import { uiCommands } from "$domain/ui-commands";
  import VoiceView from "../components/bar/VoiceView.svelte";
  let { value = $bindable("") }: { value?: string } = $props();
  let open = $state(false),
    voice = $state<VoiceView>(),
    field: HTMLTextAreaElement;
  function dictate() {
    if (open) voice?.toggle();
    else open = true;
  }
  let seq = untrack(() => uiCommands.uiCommand().seq);
  $effect(() => {
    const cmd = uiCommands.uiCommand();
    if (cmd.seq !== seq && cmd.id === "work.dictate") untrack(dictate);
    seq = cmd.seq;
  });
</script>

<div class="work-bar">
  <textarea bind:this={field} bind:value></textarea>{#if open}<VoiceView
      bind:this={voice}
      oncommit={(text) => {
        value = [value.trimEnd(), text].filter(Boolean).join(" ");
        open = false;
        void tick().then(() => field.focus());
      }}
      onclose={() => (open = false)}
    />{:else}<button onclick={dictate}>Dictate</button>{/if}
</div>
