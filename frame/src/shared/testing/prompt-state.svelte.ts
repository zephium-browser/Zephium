import type { WebExtensionAccessRequestView, WebExtensionReview } from "$shared/ipc/bindings";

/** Reactive stand-ins for the preferences and webext domain modules in prompt tests. */
export const promptPreferences = $state({ layout: "vertical" });

export const promptState = $state({
  review: null as WebExtensionReview | null,
  access: null as WebExtensionAccessRequestView | null,
  confirming: false,
  answering: false,
  error: null as string | null,
  accessError: null as string | null,
});

export function resetPromptState(): void {
  promptPreferences.layout = "vertical";
  promptState.review = null;
  promptState.access = null;
  promptState.confirming = false;
  promptState.answering = false;
  promptState.error = null;
  promptState.accessError = null;
}
