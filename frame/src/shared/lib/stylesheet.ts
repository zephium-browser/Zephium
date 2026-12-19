const retries = new WeakMap<HTMLLinkElement, Promise<void>>();

/** Vite remembers a failed preload. Restore the link in its original cascade
 *  position before importing the view again, once for all of its callers. */
export function retryStylesheet(failed: HTMLLinkElement): Promise<void> {
  const pending = retries.get(failed);
  if (pending) return pending;
  const retry = new Promise<void>((resolve, reject) => {
    const link = failed.cloneNode() as HTMLLinkElement;
    link.onload = () => {
      link.onload = link.onerror = null;
      failed.remove();
      resolve();
    };
    link.onerror = () => {
      link.onload = link.onerror = null;
      retries.delete(failed);
      link.remove();
      const file = link.href.split(/[?#]/u, 1)[0]?.split("/").at(-1);
      reject(new Error(`Unable to load ${file || "stylesheet"}`));
    };
    if (failed.isConnected) failed.after(link);
    else document.head.append(link);
  });
  retries.set(failed, retry);
  return retry;
}
