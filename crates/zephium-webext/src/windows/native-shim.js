// Windows native messaging bridge for extension contexts. Chrome's own
// runtime.connectNative/sendNativeMessage cannot reach Windows registry hosts
// inside WebView2, so this forwards them to the hidden host page, which talks
// to the browser process. The browser validates the extension identity from
// that owned page; nothing here sends or trusts an extension id.
(() => {
  const root = globalThis;
  if (root.__zephiumNativeShim) return;
  const chromeApi = root.chrome;
  const runtime = chromeApi?.runtime;
  if (!runtime || typeof runtime.getManifest !== 'function') return;
  let manifest;
  try { manifest = runtime.getManifest(); } catch { return; }
  const declared = [
    ...(Array.isArray(manifest?.permissions) ? manifest.permissions : []),
    ...(Array.isArray(manifest?.optional_permissions) ? manifest.optional_permissions : []),
  ];
  if (!declared.includes('nativeMessaging')) return;
  root.__zephiumNativeShim = true;

  const BROKER = '__zephiumNative';
  const EXITED = 'Native host has exited.';
  const DISCONNECTED = 'Attempting to use a disconnected port object';
  const RETRY_MS = 50;
  const MAX_RETRIES = 100;

  const event = () => {
    const listeners = new Set();
    return {
      addListener: listener => { if (typeof listener === 'function') listeners.add(listener); },
      removeListener: listener => listeners.delete(listener),
      hasListener: listener => listeners.has(listener),
      _emit: (...args) => {
        for (const listener of [...listeners]) {
          try { listener(...args); } catch (error) {
            try { root.console?.error(error); } catch {}
          }
        }
      },
    };
  };

  // Match the callback API's synchronous lastError lifetime.
  const withLastError = (message, callback) => {
    const descriptor = Object.getOwnPropertyDescriptor(runtime, 'lastError');
    try {
      Object.defineProperty(runtime, 'lastError', {configurable: true, value: message ? {message} : undefined});
      return callback();
    } finally {
      if (descriptor) Object.defineProperty(runtime, 'lastError', descriptor);
      else delete runtime.lastError;
    }
  };

  const serialize = (value, call) => {
    if (value === undefined) throw new TypeError(`Invalid call to runtime.${call}(): message is undefined`);
    let text;
    try { text = JSON.stringify(value); } catch {
      throw new TypeError(`Invalid call to runtime.${call}(): message is not JSON-serializable`);
    }
    if (text === undefined) throw new TypeError(`Invalid call to runtime.${call}(): message is not JSON-serializable`);
    return JSON.parse(text);
  };

  const openBroker = (onMessage, onClosed) => {
    let port = null;
    let ready = false;
    let closed = false;
    let attempts = 0;
    let retryTimer = null;
    const outbox = [];

    const fail = error => {
      if (closed) return;
      closed = true;
      if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
      outbox.length = 0;
      onClosed(error || EXITED);
    };

    const connect = () => {
      if (closed) return;
      let next;
      try { next = runtime.connect({name: BROKER}); } catch (error) {
        fail(String(error?.message || error));
        return;
      }
      port = next;
      let hello = false;
      next.onMessage.addListener(message => {
        if (closed || port !== next) return;
        if (!hello && message?.op === 'hello') {
          hello = true;
          ready = true;
          attempts = 0;
          for (const queued of outbox.splice(0)) {
            try { next.postMessage(queued); } catch { fail(EXITED); return; }
          }
          return;
        }
        onMessage(message);
      });
      next.onDisconnect.addListener(() => {
        if (closed || port !== next) return;
        const error = runtime.lastError?.message;
        if (!hello && attempts < MAX_RETRIES) {
          // The hidden host page may still be loading after extension start.
          attempts += 1;
          retryTimer = setTimeout(() => { retryTimer = null; connect(); }, RETRY_MS);
          return;
        }
        fail(hello ? (error || EXITED)
          : (error || 'Could not establish connection. Receiving end does not exist.'));
      });
    };

    connect();
    return {
      send(message) {
        if (closed) return false;
        if (!ready) { outbox.push(message); return true; }
        try { port.postMessage(message); return true; } catch { return false; }
      },
      close() {
        if (closed) return;
        closed = true;
        outbox.length = 0;
        if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
        try { port?.disconnect(); } catch {}
      },
    };
  };

  const connectNative = host => {
    if (typeof host !== 'string' || !host) {
      throw new TypeError('Invalid call to runtime.connectNative(): host name must be a string');
    }
    const onMessage = event();
    const onDisconnect = event();
    const local = 1;
    let connected = false;
    let disconnected = false;
    const queue = [];
    let broker = null;

    const finish = error => {
      if (disconnected) return;
      disconnected = true;
      queue.length = 0;
      broker?.close();
      withLastError(error || EXITED, () => onDisconnect._emit(port));
    };

    const port = {
      name: host,
      onMessage,
      onDisconnect,
      postMessage(message) {
        if (disconnected) throw new Error(DISCONNECTED);
        const data = serialize(message, 'connectNative');
        // Queue until the browser confirms the host process has started.
        if (!connected) { queue.push(data); return; }
        if (!broker.send({op: 'message', port: local, data})) finish(EXITED);
      },
      disconnect() {
        if (disconnected) return;
        disconnected = true;
        queue.length = 0;
        broker?.send({op: 'disconnect', port: local});
        broker?.close();
      },
    };

    broker = openBroker(message => {
      if (!message || typeof message !== 'object') return;
      if (message.op === 'connected') {
        connected = true;
        for (const data of queue.splice(0)) {
          if (!broker.send({op: 'message', port: local, data})) { finish(EXITED); return; }
        }
      } else if (message.op === 'message') {
        if (message.port !== local) return;
        onMessage._emit(message.data);
      } else if (message.op === 'disconnect') {
        if (message.port !== local) return;
        finish(message.error || EXITED);
      }
    }, error => finish(error));
    broker.send({op: 'connect', port: local, host});
    return port;
  };

  const sendNativeMessage = (host, message, callback) => {
    if (typeof host !== 'string' || !host) {
      const error = new TypeError('Invalid call to runtime.sendNativeMessage(): host name must be a string');
      if (typeof callback === 'function') {
        withLastError(error.message, () => callback());
        return;
      }
      return Promise.reject(error);
    }
    let data;
    try { data = serialize(message, 'sendNativeMessage'); } catch (error) {
      if (typeof callback === 'function') {
        withLastError(String(error?.message || error), () => callback());
        return;
      }
      return Promise.reject(error);
    }
    const promise = new Promise((resolve, reject) => {
      const requestId = 1;
      let settled = false;
      const broker = openBroker(reply => {
        if (settled || !reply || reply.op !== 'reply' || reply.requestId !== requestId) return;
        settled = true;
        broker.close();
        if (reply.error) reject(new Error(reply.error));
        else resolve(reply.data);
      }, error => {
        if (settled) return;
        settled = true;
        reject(new Error(error || EXITED));
      });
      broker.send({op: 'send', requestId, host, message: data});
    });
    if (typeof callback !== 'function') return promise;
    promise.then(value => callback(value), error => withLastError(error.message, () => callback()));
  };

  const patch = (name, value) => {
    try {
      Object.defineProperty(runtime, name, {
        configurable: true, enumerable: true, writable: true, value,
      });
    } catch {
      try { runtime[name] = value; } catch {}
    }
  };
  patch('connectNative', connectNative);
  patch('sendNativeMessage', sendNativeMessage);
})();
