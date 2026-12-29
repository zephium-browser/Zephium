<script lang="ts">
  import { webext } from "$domain/webext";
  import * as m from "$shared/i18n/messages";
  import type { WebExtensionAccessRequestView, WebExtensionReview } from "$shared/ipc/bindings";
  import PromptFailure from "$shared/ui/PromptFailure";
  import { loadAccess, loadReview } from "./prompts";
  import PromptSheet from "./PromptSheet.svelte";

  let {
    review,
    access,
  }: {
    review: WebExtensionReview | null;
    access: WebExtensionAccessRequestView | null;
  } = $props();

  const id = $props.id();
  let attempt = $state(0);

  function deny(request: WebExtensionAccessRequestView) {
    const current = webext.accessRequest();
    if (
      current?.request === request.request &&
      current.profile_id === request.profile_id &&
      current.extension_id === request.extension_id
    )
      void webext.answerAccess(false);
  }
</script>

{#snippet unavailable(label: string, busy: boolean, dismiss: () => void, failure: string | null)}
  <PromptSheet labelledby={id} describedby={id + "-actions"}>
    <PromptFailure {id} {label} {busy} {failure} {dismiss} retry={() => attempt++} />
  </PromptSheet>
{/snippet}

{#if review}
  {#key `${review.review_id}:${attempt}`}
    {@const reviewId = review.review_id}
    {#await loadReview() then { default: Review }}
      <Review {review} />
    {:catch}
      {@render unavailable(
        m.webext_review_cancel(),
        webext.isConfirming(),
        () => webext.cancel(reviewId),
        null,
      )}
    {/await}
  {/key}
{:else if access}
  {#key `${access.profile_id}:${access.extension_id}:${access.request}:${attempt}`}
    {@const request = access}
    {#await loadAccess() then { default: Access }}
      <Access request={access} />
    {:catch}
      {@render unavailable(
        m.webext_access_prompt_deny(),
        webext.isAnswering(),
        () => deny(request),
        webext.accessError(),
      )}
    {/await}
  {/key}
{/if}
