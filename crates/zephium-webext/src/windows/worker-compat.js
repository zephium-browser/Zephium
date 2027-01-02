// WebView2 creates native tabs but may omit the tabs.create result. Keep native
// ownership and events; match URLs first, then FIFO when URLs are unavailable.
(() => {
  // The worker's `chrome` global can be replaced later (Proton Pass does);
  // keep the native objects seen at load time.
  const tabs = chrome.tabs;
  const runtime = chrome.runtime;
  if (!tabs?.create || !tabs.onCreated || !runtime) return;
  const create = tabs.create;
  const pending = [];
  const awaitingEvent = new Set();
  const maxRememberedIds = 128;
  const events = new Map();
  let issued = 0;
  const normalize = value => {
    if (typeof value !== 'string' || !value) return null;
    try { return new URL(value, runtime.getURL('/')).href; } catch { return null; }
  };
  const settle = () => {
    if (!events.size) return;
    const available = pending.slice();
    const mixed = available.some(r => r.url !== available[0].url);
    const queue = [...events.values()];
    if (mixed) queue.sort((a, b) => Number(!a.url) - Number(!b.url));
    for (const [index, {tab, url, lastRequest}] of queue.entries()) {
      const matches = r => r.order <= lastRequest && (!url || !r.url || r.url === url);
      if (mixed && !url) {
        const choices = available.filter(matches);
        if (choices.length > queue.length - index && choices.some(r => r.url !== choices[0].url)) return;
      }
      const request = (url && available.find(r => r.order <= lastRequest && r.url === url)) ||
        available.find(matches);
      if (request) {
        available.splice(available.indexOf(request), 1);
        if (pending.some(r => !r.nativeDone && matches(r))) continue;
        request.finish(tab);
      }
      events.delete(tab.id);
    }
  };
  const onCreated = tab => {
    if (!Number.isInteger(tab?.id) || awaitingEvent.delete(tab.id)) return;
    events.set(tab.id, {tab, url: normalize(tab.pendingUrl || tab.url), lastRequest: issued});
    settle();
  };
  tabs.create = function (properties, callback) {
    const promise = new Promise((resolve, reject) => {
      const request = {order: ++issued, url: normalize(properties?.url), nativeDone: false};
      const remove = () => {
        clearTimeout(timer);
        const index = pending.indexOf(request);
        if (index !== -1) pending.splice(index, 1);
        if (!pending.length) tabs.onCreated.removeListener(onCreated);
      };
      request.finish = tab => { remove(); resolve(tab); };
      const fail = error => {
        remove();
        reject(error);
        settle();
      };
      const timer = setTimeout(() => fail(new Error('Native tab creation timed out')), 15000);
      if (!pending.length) tabs.onCreated.addListener(onCreated);
      pending.push(request);
      try {
        Reflect.apply(create, this, [properties, tab => {
          const error = runtime.lastError;
          if (!pending.includes(request)) return;
          if (error) { fail(new Error(error.message)); return; }
          request.nativeDone = true;
          if (Number.isInteger(tab?.id)) {
            if (!events.delete(tab.id)) {
              awaitingEvent.add(tab.id);
              if (awaitingEvent.size > maxRememberedIds) awaitingEvent.delete(awaitingEvent.values().next().value);
            }
            request.finish(tab);
          }
          settle();
        }]);
      } catch (error) { fail(error); }
    });
    if (typeof callback !== 'function') return promise;
    promise.then(callback, error => {
      // Match the callback API's synchronous lastError lifetime.
      const descriptor = Object.getOwnPropertyDescriptor(runtime, 'lastError');
      try {
        Object.defineProperty(runtime, 'lastError', {configurable: true, value: {message: error.message}});
        callback();
      } finally {
        if (descriptor) Object.defineProperty(runtime, 'lastError', descriptor);
        else delete runtime.lastError;
      }
    });
  };
})();

// The host relays an explicit toolbar click through our own extension page.
// Native listeners stay registered so any future native action route still works.
(() => {
  const {action, tabs, runtime} = chrome;
  const event = action?.onClicked;
  if (!event || !runtime) return;
  const listeners = new Set();
  const add = event.addListener, remove = event.removeListener;
  event.addListener = function (listener) {
    Reflect.apply(add, this, [listener]); listeners.add(listener);
  };
  event.removeListener = function (listener) {
    Reflect.apply(remove, this, [listener]); listeners.delete(listener);
  };
  runtime.onMessage.addListener((message, sender, reply) => {
    if (sender.id !== runtime.id ||
        sender.url !== runtime.getURL('zephium-windows-host/host.html') ||
        message?.__zephiumActionClick !== true || !Number.isInteger(message.tabId)) return;
    (async () => {
      const tab = await tabs.get(message.tabId);
      if (!await action.isEnabled(tab.id) || await action.getPopup({tabId: tab.id}))
        throw new Error('Action changed before click');
      for (const listener of [...listeners]) {
        try { Promise.resolve(listener(tab)).catch(() => {}); } catch { /* Other listeners still run. */ }
      }
      return {dispatched: true};
    })().then(reply, error => reply({error: String(error)}));
    return true;
  });
})();
