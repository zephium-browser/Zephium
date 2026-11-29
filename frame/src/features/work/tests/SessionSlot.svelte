<script lang="ts">
  import { onMount } from "svelte";
  import type { SessionStartProps, SessionViewProps } from "$domain/sessions";
  let props: SessionStartProps | SessionViewProps = $props();
  let dialog = $state<HTMLDialogElement>();
  onMount(() => {
    if ("mode" in props) dialog?.showModal();
  });
</script>

{#if "mode" in props}
  <dialog bind:this={dialog} aria-label={props.mode}>
    <button onclick={() => "onstarted" in props && props.onstarted("boot")}>Admit fixture</button>
    <button onclick={props.onclose}>Close fixture</button>
  </dialog>
{:else}
  <header>
    <h1>Session fixture</h1>
    <span>{props.taskTitle}</span>
  </header>
{/if}
