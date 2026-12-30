// One pending host read, with a single slot for motion between reads. No
// native method is exposed. Capture the document's own accessors at start.
(() => {
  if (self !== top) return;
  const Pending = Promise;
  const later = setTimeout.bind(window);
  const cancel = clearTimeout.bind(window);
  const y = Object.getOwnPropertyDescriptor(window, "scrollY")?.get?.bind(window);
  const round = Math.round, min = Math.min, max = Math.max;
  let wake, queued, timer, moving = false, announced = false, sampled = false;
  // Scripted scrolls also produce trusted scroll events. Allow one automatic
  // save until another physical interaction. Leave and quit can still sample.
  let allowed = true;
  const report = () => {
    if (!wake || (!moving && queued === undefined)) return;
    const resolve = wake;
    wake = undefined;
    if (!announced) {
      announced = true;
      resolve("moving");
    } else {
      const value = queued;
      queued = undefined;
      announced = false;
      resolve(value);
    }
  };
  const position = () => min(2147483647, max(0, round(y ? y() : window.scrollY)));
  const rest = (leaving = false) => {
    timer = undefined;
    if (!moving || (!allowed && !leaving)) return;
    allowed = moving = sampled = false;
    queued = (leaving ? "leave " : "") + position();
    report();
  };
  const settle = () => {
    if (timer !== undefined) cancel(timer);
    timer = later(rest, 600);
  };
  const ends = "onscrollend" in document;
  document.addEventListener("scroll", (event) => {
    if (!event.isTrusted || event.target !== document) return;
    if (!moving || sampled) {
      if (sampled) announced = false;
      sampled = false;
      moving = true;
      queued = undefined;
      if (!announced) report();
    }
    if (!allowed) return;
    if (!ends) settle();
    else if (timer !== undefined) {
      cancel(timer);
      timer = undefined;
    }
  }, { passive: true });
  if (ends) document.addEventListener("scrollend", (event) => {
    if (event.isTrusted && event.target === document && moving && allowed) settle();
  }, { passive: true });
  const input = (event) => {
    if (event.isTrusted) allowed = true;
  };
  for (const type of ["wheel", "pointerdown", "keydown", "touchstart"])
    addEventListener(type, input, { capture: true, passive: true });
  addEventListener("pagehide", (event) => {
    if (event.isTrusted && moving) {
      if (timer !== undefined) cancel(timer);
      rest(true);
    }
  });
  Object.defineProperty(window, "__zephiumScroll", {
    value: (read) => {
      if (read === true) {
        sampled = moving;
        return position();
      }
      return new Pending((resolve) => {
        if (wake) wake(null);
        wake = resolve;
        if (!announced || queued !== undefined) report();
      });
    }
  });
})();
