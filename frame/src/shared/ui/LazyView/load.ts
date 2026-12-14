import { retryStylesheet } from "$shared/lib/stylesheet";

const missing = new WeakMap<object, HTMLLinkElement[]>();

// Capture styles at the inner import, even when it follows an async feature
// entry. Start after any outer LazyView has finished collecting links so the
// two loaders never retry the same stylesheet independently.
export function withStyleRetry<T>(loader: () => Promise<T>): () => Promise<T> {
  return () => Promise.resolve().then(() => loadView(loader, loader));
}

export async function loadView<T>(loader: () => Promise<T>, key: object): Promise<T> {
  const failed = missing.get(key);
  if (failed) {
    await Promise.all(failed.map(retryStylesheet));
    missing.delete(key);
  }

  // Vite appends the links synchronously and settles them before reporting
  // a preload failure. Limit recovery to links added by this loader.
  const head = document.head;
  const before = head.lastElementChild;
  const pending = loader();
  const capture = new AbortController();
  const failures: HTMLLinkElement[] = [];
  let node = before ? before.nextElementSibling : head.firstElementChild;
  while (node) {
    if (node instanceof HTMLLinkElement && node.rel === "stylesheet") {
      const link = node;
      // Record the error before the preload listener rejects the import.
      link.addEventListener("error", () => failures.push(link), {
        capture: true,
        signal: capture.signal,
      });
    }
    node = node.nextElementSibling;
  }
  try {
    return await pending;
  } catch (error) {
    if (failures.length) missing.set(key, failures);
    throw error;
  } finally {
    capture.abort();
  }
}
