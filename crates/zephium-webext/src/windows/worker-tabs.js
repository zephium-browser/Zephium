// Narrow worker-side compatibility for WebView2's native tab model. The active
// controller binding comes only from our own hidden host page; every other
// extension API stays Chromium's.
(() => {
  const chromeObject = chrome;
  const tabs = chromeObject?.tabs;
  const runtime = chromeObject?.runtime;
  if (!tabs?.query || !runtime) return;
  const query = tabs.query;
  const detectLanguage = tabs.detectLanguage;
  const scripting = chromeObject.scripting;
  const i18n = chromeObject.i18n;
  const hostUrl = (() => {
    try { return runtime.getURL('zephium-windows-host/host.html'); } catch { return null; }
  })();
  const hiddenPrefix = (() => {
    try { return runtime.getURL('zephium-windows-host/'); } catch { return null; }
  })();

  let binding = null;
  let pendingPull = null;
  const validBinding = value => value && Number.isInteger(value.windowId) && Number.isInteger(value.tabId)
    ? {windowId: value.windowId, tabId: value.tabId}
    : null;

  // Internal control messages are consumed by our native listener below and
  // must never reach the extension's own runtime.onMessage listeners.
  const onMessage = runtime.onMessage;
  const nativeAdd = onMessage?.addListener?.bind(onMessage);
  const nativeRemove = onMessage?.removeListener?.bind(onMessage);
  const nativeHas = onMessage?.hasListener?.bind(onMessage);
  const wrappedListeners = new Map();
  const isInternal = message => message !== null && typeof message === 'object' &&
    (Object.prototype.hasOwnProperty.call(message, '__zephiumActiveTab') ||
      message.__zephiumGetActiveTab === true);
  const wrapListener = listener => {
    if (typeof listener !== 'function') return listener;
    let entry = wrappedListeners.get(listener);
    if (!entry) {
      entry = function (message, sender, reply) {
        if (isInternal(message)) return undefined;
        return listener.call(this, message, sender, reply);
      };
      wrappedListeners.set(listener, entry);
    }
    return entry;
  };
  if (onMessage && nativeAdd) {
    onMessage.addListener = function (listener) {
      return nativeAdd(wrapListener(listener));
    };
    if (nativeRemove) onMessage.removeListener = function (listener) {
      if (wrappedListeners.has(listener)) {
        const entry = wrappedListeners.get(listener);
        wrappedListeners.delete(listener);
        return nativeRemove(entry);
      }
      return nativeRemove(listener);
    };
    if (nativeHas) onMessage.hasListener = function (listener) {
      return nativeHas(wrappedListeners.get(listener) || listener);
    };
    nativeAdd((message, sender) => {
      if (message === null || typeof message !== 'object' ||
          !Object.prototype.hasOwnProperty.call(message, '__zephiumActiveTab')) return;
      if (sender?.id !== runtime.id || (sender.url && hostUrl && sender.url !== hostUrl)) return;
      binding = message.__zephiumActiveTab === null ? null : validBinding(message.__zephiumActiveTab);
    });
  }
  if (tabs.onRemoved?.addListener) {
    tabs.onRemoved.addListener(tabId => {
      if (binding && binding.tabId === tabId) binding = null;
    });
  }

  const pullBinding = () => {
    if (binding) return Promise.resolve(binding);
    if (pendingPull) return pendingPull;
    pendingPull = new Promise(resolve => {
      let settled = false;
      const finish = value => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        pendingPull = null;
        resolve(validBinding(value));
      };
      const timer = setTimeout(() => finish(null), 500);
      try {
        const result = runtime.sendMessage({__zephiumGetActiveTab: true});
        if (result && typeof result.then === 'function') {
          result.then(response => finish(response), () => finish(null));
        } else {
          finish(null);
        }
      } catch { finish(null); }
    });
    return pendingPull;
  };

  const needsBinding = queryInfo => queryInfo !== null && typeof queryInfo === 'object' &&
    queryInfo.active === true && queryInfo.windowId === undefined;
  const rewrite = (queryInfo, bound) => {
    const copy = {...queryInfo, windowId: bound.windowId};
    delete copy.currentWindow;
    delete copy.lastFocusedWindow;
    delete copy.windowType;
    return copy;
  };
  const filterTabs = result => {
    if (!Array.isArray(result) || !hiddenPrefix) return result;
    const filtered = result.filter(tab =>
      typeof tab?.url !== 'string' || !tab.url.startsWith(hiddenPrefix));
    return filtered.length === result.length ? result : filtered;
  };

  tabs.query = function (queryInfo, callback) {
    const hasCallback = typeof callback === 'function';
    const run = bound => {
      const effective = bound ? rewrite(queryInfo, bound) : queryInfo;
      if (!hasCallback) {
        const result = Reflect.apply(query, this, [effective]);
        return result && typeof result.then === 'function' ? result.then(filterTabs) : result;
      }
      return Reflect.apply(query, this, [effective, result => callback(filterTabs(result))]);
    };
    if (!needsBinding(queryInfo)) return run(null);
    if (binding) return run(binding);
    if (!hasCallback) {
      return pullBinding().then(pulled => run(binding || pulled));
    }
    void pullBinding().then(pulled => {
      try {
        run(binding || pulled);
      } catch (error) {
        const descriptor = Object.getOwnPropertyDescriptor(runtime, 'lastError');
        try {
          Object.defineProperty(runtime, 'lastError', {configurable: true,
            value: {message: String(error?.message || error)}});
          callback([]);
        } finally {
          if (descriptor) Object.defineProperty(runtime, 'lastError', descriptor);
          else delete runtime.lastError;
        }
      }
    });
    return undefined;
  };

  // WebView2 159 never completes native tabs.detectLanguage. Fall back after a
  // short bound to chrome.i18n detection in the page's isolated world.
  if (typeof detectLanguage === 'function') {
    const DETECT_TIMEOUT = 400;
    const detectInPage = async tabId => {
      if (!scripting?.executeScript || !i18n?.detectLanguage) return '';
      let target = Number.isInteger(tabId) ? tabId : binding?.tabId;
      if (!Number.isInteger(target)) {
        const pulled = await pullBinding();
        target = (binding || pulled)?.tabId;
      }
      if (!Number.isInteger(target)) return '';
      try {
        const results = await scripting.executeScript({
          target: {tabId: target, frameIds: [0]},
          func: async () => {
            const text = (document.body?.innerText || document.documentElement?.textContent || '').slice(0, 2000);
            if (!text.trim() || !chrome?.i18n?.detectLanguage) return '';
            return await new Promise(resolve => {
              try {
                chrome.i18n.detectLanguage(text, result => {
                  const language = result?.languages?.[0]?.language;
                  resolve(typeof language === 'string' ? language : '');
                });
              } catch { resolve(''); }
            });
          }
        });
        const language = results?.[0]?.result;
        return typeof language === 'string' ? language : '';
      } catch {
        return '';
      }
    };
    tabs.detectLanguage = function (tabId, callback) {
      let target = tabId;
      let done = callback;
      if (typeof tabId === 'function') { done = tabId; target = undefined; }
      const hasCallback = typeof done === 'function';
      let settled = false;
      let timer;
      let resolvePromise;
      const promise = hasCallback ? null : new Promise(resolve => {
        resolvePromise = resolve;
      });
      const finish = language => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (hasCallback) {
          try { done(language); } catch (error) { setTimeout(() => { throw error; }, 0); }
        } else if (resolvePromise) {
          resolvePromise(language);
        }
      };
      const fallback = () => {
        detectInPage(target).then(language => finish(language), () => finish(''));
      };
      timer = setTimeout(fallback, DETECT_TIMEOUT);
      const nativeCallback = language => {
        const error = runtime.lastError;
        if (error) { finish(''); return; }
        finish(typeof language === 'string' ? language : '');
      };
      try {
        if (Number.isInteger(target)) {
          Reflect.apply(detectLanguage, this, [target, nativeCallback]);
        } else {
          Reflect.apply(detectLanguage, this, [nativeCallback]);
        }
      } catch {
        fallback();
      }
      return hasCallback ? undefined : promise;
    };
  }
})();
