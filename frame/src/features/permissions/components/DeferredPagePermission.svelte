<script lang="ts">
  import { pagePermissions as permissions } from "$domain/permissions";
  import type { PagePermissionPromptEntryView } from "$shared/ipc/bindings";
  import PromptFailure from "$shared/ui/PromptFailure";
  import { loadPrompt } from "./prompt";

  let { prompt }: { prompt: PagePermissionPromptEntryView } = $props();
  const id = $props.id();
  let attempt = $state(0);
</script>

{#key `${prompt.profile_id}:${prompt.item_id}:${prompt.request_id}:${attempt}`}
  {#await loadPrompt() then { default: PagePermissionPrompt }}
    <PagePermissionPrompt {prompt} />
  {:catch}
    <div
      class={prompt.in_sidebar
        ? "mb-2"
        : "fixed inset-0 z-50 flex items-center justify-center bg-canvas/80 p-4"}
    >
      <div
        role="alertdialog"
        aria-modal={!prompt.in_sidebar || undefined}
        aria-labelledby={id}
        data-zephium-page-permission-prompt
        class={prompt.in_sidebar
          ? "rounded-row bg-fill p-2.5"
          : "w-full max-w-sm rounded-row bg-canvas p-4"}
      >
        <PromptFailure
          {id}
          inline={prompt.in_sidebar}
          busy={permissions.busy()}
          failure={permissions.failure()}
          dismiss={() => permissions.respond(prompt, "dismiss")}
          retry={() => attempt++}
        />
      </div>
    </div>
  {/await}
{/key}
