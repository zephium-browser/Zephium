// A WebView can remember a failed module URL for the life of the page.
// Give the next attempt a second, build-resolved URL, keeping both views lazy.
function recoverable<T>(load: () => Promise<T>, retry: () => Promise<T>): () => Promise<T> {
  let current = load;
  return async () => {
    try {
      return await current();
    } catch (error) {
      current = retry;
      throw error;
    }
  };
}

export const loadEditor = recoverable(
  () => import("./SpaceEditor.svelte"),
  import.meta.glob<typeof import("./SpaceEditor.svelte")>("./SpaceEditor.svelte", {
    query: "?import",
  })["./SpaceEditor.svelte"]!,
);

export const loadSwitcher = recoverable(
  () => import("./SpaceSwitcher.svelte"),
  import.meta.glob<typeof import("./SpaceSwitcher.svelte")>("./SpaceSwitcher.svelte", {
    query: "?import",
  })["./SpaceSwitcher.svelte"]!,
);
