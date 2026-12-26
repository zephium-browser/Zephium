// Only the owned management page receives browser answers. An extension
// content script shares the ID but never the extension document origin.
(() => {
  const {runtime, webview} = chrome;
  if (!webview) return;
  const origin = runtime.getURL('/');
  const worker = runtime.getManifest().background?.service_worker;
  const waiting = new Map();
  const post = data => webview.postMessage(JSON.stringify(data));
  webview.addEventListener('message', event => {
    const {ticket, result} = event.data || {};
    waiting.get(ticket)?.(result);
  });
  runtime.onConnect.addListener(port => {
    const {sender} = port;
    if (port.name !== 'zephium-access' || sender?.id !== runtime.id ||
        !sender.url?.startsWith(origin)) return;
    let used = false;
    port.onMessage.addListener(({op, value}) => {
      if (used) return;
      used = true;
      const respond = result => {
        try { port.postMessage({zephiumAccess: result}); } catch { /* Sender retired. */ }
      };
      if (!['ask', 'read', 'remove', 'privacy'].includes(op) || waiting.size >= 8) return respond(false);
      const ticket = crypto.randomUUID();
      const request = {kind: 'access', ticket, op, value};
      const payload = JSON.stringify(request);
      if (payload.length > 12000) return respond(false);
      const timer = setTimeout(cancel, op === 'ask' ? 27000 : 2000);
      function finish(result) {
        if (!waiting.delete(ticket)) return;
        clearTimeout(timer);
        respond(result);
      }
      function cancel() {
        if (!waiting.has(ticket)) return;
        finish(false);
        if (op === 'ask') post({kind: 'access', ticket, op: 'cancel'});
      }
      port.onDisconnect.addListener(cancel);
      waiting.set(ticket, finish);
      try {
        if (op !== 'ask') post(request);
        else if (navigator.userActivation?.isActive) {
          // No native window is created. NewWindowRequested supplies the
          // trusted activation flag that a page message cannot attest.
          window.open('about:blank#access=' + encodeURIComponent(payload), '_blank');
        } else if (worker && sender.url === runtime.getURL(worker)) {
          post({...request, op: 'toolbar'});
        } else finish(false);
      } catch { finish(false); }
    });
  });
})();
