// WebView2 gives every view its own one-tab window and closes a removed window
// by closing the top-level window hosting it: the whole browser. Remove the
// window's tabs instead; each view's own close policy then decides.
(() => {
  const {windows, tabs, runtime} = globalThis.chrome ?? {};
  if (typeof windows?.remove !== 'function' || typeof tabs?.query !== 'function' ||
      typeof tabs.remove !== 'function' || !runtime) return;
  const {query, remove} = tabs;
  windows.remove = function (windowId, callback) {
    const promise = (async () => {
      if (!Number.isInteger(windowId)) throw new TypeError('windowId must be an integer.');
      const found = await Reflect.apply(query, tabs, [{windowId}]);
      if (!found.length) throw new Error(`No window with id: ${windowId}.`);
      await Reflect.apply(remove, tabs, [found.map(tab => tab.id)]);
    })();
    if (typeof callback !== 'function') return promise;
    promise.then(() => callback(), error => {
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
