// Says whether a page did something with Escape: refused the key, shut a
// dialog or a menu, changed what it shows or moved the keyboard. The host
// supplies `tell`, which hears "key" as each press begins and "used" after.
(tell) => {
  "use strict";
  const open = (selector) => {
    // An engine that does not know the selector has nothing of that kind open.
    try { return document.querySelector(selector) !== null; } catch { return false; }
  };
  const changed = (record) => record.type !== "attributes"
    || record.oldValue !== record.target.getAttribute(record.attributeName);
  let stop = null;
  const done = () => { stop?.(); stop = null; };
  addEventListener("keydown", (event) => {
    if (!event.isTrusted || event.key !== "Escape" || event.isComposing
      || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    done();
    tell("key");
    const used = () => { done(); tell("used"); };
    // A held key closes what is open and goes no further.
    if (event.repeat || document.fullscreenElement
      || open("dialog:modal") || open(":popover-open")) return used();
    const seen = new MutationObserver((records) => { if (records.some(changed)) used(); });
    const all = { subtree: true, childList: true, characterData: true,
      attributes: true, attributeOldValue: true };
    seen.observe(document, all);
    for (const node of event.composedPath()) {
      if (node instanceof ShadowRoot) seen.observe(node, all);
    }
    addEventListener("focusout", used, true);
    stop = () => { seen.disconnect(); removeEventListener("focusout", used, true); };
    // What the page does with the key, it does before the next task.
    setTimeout(() => { if (event.defaultPrevented) used(); done(); }, 0);
  }, true);
}
