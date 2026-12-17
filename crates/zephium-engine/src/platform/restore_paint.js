(async () => {
  if (document.readyState !== "complete" && !performance.getEntriesByType("paint").length) {
    await new Promise(resolve => {
      let observer;
      const ready = () => {
        observer?.disconnect();
        window.removeEventListener("load", ready);
        resolve();
      };
      window.addEventListener("load", ready, { once: true });
      if (typeof PerformanceObserver !== "undefined" && PerformanceObserver.supportedEntryTypes?.includes("paint")) {
        observer = new PerformanceObserver(list => {
          if (list.getEntriesByType("paint").length) ready();
        });
        observer.observe({ type: "paint", buffered: true });
      }
    });
  }
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  return true;
})()
