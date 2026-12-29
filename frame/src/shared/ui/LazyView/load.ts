import { retryStylesheet } from "$shared/lib/stylesheet";

const missing = new WeakMap<object, HTMLLinkElement[]>();

export function withStyleRetry<T>(loader: () => Promise<T>): () => Promise<T> {
  return () => Promise.resolve().then(() => loadView(loader, loader));
}

export async function loadView<T>(loader: () => Promise<T>, key: object): Promise<T> {
  const failed = missing.get(key);
  if (failed) {
    await Promise.all(failed.map(retryStylesheet));
    missing.delete(key);
  }

  const head = document.head;
  const before = head.lastElementChild;
  const pending = loader();
  const capture = new AbortController();
  const failures: HTMLLinkElement[] = [];
  let node = before ? before.nextElementSibling : head.firstElementChild;
  while (node) {
    if (node instanceof HTMLLinkElement && node.rel === "stylesheet") {
      const link = node;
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
