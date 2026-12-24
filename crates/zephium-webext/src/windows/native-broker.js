// Relays extension contexts' native messaging ports to the browser process.
// This runs only in the owned hidden extension page. The browser derives the
// extension identity from that page's install binding and origin; messages
// sent here never carry an extension id.
(() => {
  const webview = chrome.webview;
  const runtime = chrome.runtime;
  if (!webview || typeof webview.addEventListener !== 'function' || !runtime?.onConnect) return;
  const BROKER = '__zephiumNative';
  let nextChannel = 0;
  let nextRequest = 0;
  const channels = new Map();
  const requests = new Map();

  const toHost = message => {
    try { webview.postMessage(JSON.stringify({kind: 'native', ...message})); } catch {}
  };

  const disconnectAll = () => {
    for (const channel of [...channels.keys()]) {
      channels.delete(channel);
      toHost({op: 'disconnect', channel});
    }
    for (const requestId of [...requests.keys()]) {
      requests.delete(requestId);
      toHost({op: 'cancel', requestId});
    }
  };

  webview.addEventListener('message', event => {
    let value = event?.data;
    if (typeof value === 'string') {
      try { value = JSON.parse(value); } catch { return; }
    }
    if (!value || typeof value !== 'object' || value.kind !== 'native') return;
    if (value.op === 'connected' || value.op === 'message' || value.op === 'disconnect') {
      const entry = channels.get(value.channel);
      if (!entry) return;
      if (value.op === 'connected') {
        entry.port.postMessage({op: 'connected', port: entry.local});
      } else if (value.op === 'message') {
        entry.port.postMessage({op: 'message', port: entry.local, data: value.data});
      } else {
        channels.delete(value.channel);
        entry.port.postMessage({op: 'disconnect', port: entry.local, error: value.error});
      }
    } else if (value.op === 'reply') {
      const entry = requests.get(value.requestId);
      if (!entry) return;
      requests.delete(value.requestId);
      const reply = {op: 'reply', requestId: entry.local};
      if (Object.prototype.hasOwnProperty.call(value, 'data')) reply.data = value.data;
      if (value.error !== undefined) reply.error = value.error;
      entry.port.postMessage(reply);
    }
  });

  runtime.onConnect.addListener(port => {
    if (port.name !== BROKER) return;
    const localToChannel = new Map();
    const owned = new Set();
    port.postMessage({op: 'hello'});

    port.onMessage.addListener(message => {
      if (!message || typeof message !== 'object') return;
      if (message.op === 'connect') {
        if (!Number.isInteger(message.port) || typeof message.host !== 'string') return;
        const channel = ++nextChannel;
        localToChannel.set(message.port, channel);
        owned.add(channel);
        channels.set(channel, {port, local: message.port});
        toHost({op: 'connect', channel, host: message.host});
      } else if (message.op === 'message') {
        const channel = localToChannel.get(message.port);
        if (channel === undefined) return;
        toHost({op: 'message', channel, data: message.data});
      } else if (message.op === 'disconnect') {
        const channel = localToChannel.get(message.port);
        if (channel === undefined) return;
        localToChannel.delete(message.port);
        owned.delete(channel);
        channels.delete(channel);
        toHost({op: 'disconnect', channel});
      } else if (message.op === 'send') {
        if (!Number.isInteger(message.requestId) || typeof message.host !== 'string') return;
        const requestId = ++nextRequest;
        requests.set(requestId, {port, local: message.requestId});
        toHost({op: 'send', requestId, host: message.host, message: message.message});
      }
    });

    port.onDisconnect.addListener(() => {
      for (const channel of owned) {
        channels.delete(channel);
        toHost({op: 'disconnect', channel});
      }
      owned.clear();
      localToChannel.clear();
      for (const [requestId, entry] of [...requests]) {
        if (entry.port === port) {
          requests.delete(requestId);
          toHost({op: 'cancel', requestId});
        }
      }
    });
  });

  addEventListener('pagehide', disconnectAll, {once: true});
})();
