// WebView2 can display an invisible modal dialog even for a request that
// eventually fails. Never call its native request, including on bridge loss.
(() => {
  const {permissions, runtime} = globalThis.chrome || {};
  if (!permissions || !runtime?.id || !permissions.request) return;
  // A named port avoids racing the extension's own onMessage replies.
  const connect = runtime.connect?.bind(runtime);
  const scope = globalThis.document ? navigator.userActivation : null;
  let busy = false;
  const call = (op, value) => new Promise(resolve => {
    if (!connect) return resolve(false);
    const port = connect({name: 'zephium-access'});
    const timer = setTimeout(() => finish(false), op === 'ask' ? 30000 : 3000);
    let ended = false;
    function finish(answer) {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      resolve(answer);
      try { port.disconnect(); } catch { /* Already closed. */ }
    }
    port.onMessage.addListener(data => {
      if (data && Object.hasOwn(data, 'zephiumAccess')) finish(data.zephiumAccess);
    });
    port.onDisconnect.addListener(() => { void runtime.lastError; finish(false); });
    try { port.postMessage({op, value}); } catch { finish(false); }
  });
  const reply = (task, callback, asked) => {
    if (typeof callback !== 'function') return asked ? task : task.catch(() => false);
    task.catch(why => { if (asked) console.warn(why.message); return false; }).then(callback);
  };
  const keys = ['permissions', 'origins'];
  const normalize = value => {
    if (!value || typeof value !== 'object' || Object.keys(value).some(k => !keys.includes(k))) return;
    const spec = {};
    for (const key of keys) {
      const list = value[key] === undefined ? [] : value[key];
      if (!Array.isArray(list) || list.length > 12 ||
          !list.every(s => typeof s === 'string' && s.length && s.length <= 256)) return;
      spec[key] = [...new Set(list)];
    }
    return spec;
  };
  const native = Object.fromEntries(['contains','getAll','remove'].map(k => [k, permissions[k]?.bind(permissions)]));
  const combine = (a,b) => Object.fromEntries(keys.map(k => [k, [...new Set([...(a[k] || []), ...(b?.[k] || [])])]]));
  permissions.request = (value, callback) => reply((async () => {
    if (busy || (scope && !scope.isActive)) return false;
    const spec = normalize(value);
    if (!spec) return false;
    busy = true;
    try {
      const answer = await call('ask', spec);
      if (answer === true || await native.contains?.(spec)) return true;
      if (answer?.unavailable) throw Error(`Zephium on Windows can't give: ${answer.unavailable.join(', ')}`);
      return false;
    }
    finally { busy = false; }
  })(), callback, true);
  permissions.getAll = callback => reply((async () => combine(await native.getAll(), await call('read')))(), callback);
  permissions.contains = (value, callback) => reply((async () => {
    const spec = normalize(value);
    if (!spec) return false;
    if (await native.contains(spec)) return true;
    const known = combine(await native.getAll(), await call('read'));
    return keys.every(k => spec[k].every(p => known[k].includes(p)));
  })(), callback);
  permissions.remove = (value, callback) => reply((async () => {
    const spec = normalize(value);
    if (!spec) return false;
    const removed = await call('remove', spec);
    return await native.remove(spec).catch(() => false) || removed === true;
  })(), callback);

  // Optional privacy APIs may have no native object until granted.
  if (!runtime.getManifest().optional_permissions?.includes('privacy')) return;
  const services = {};
  for (const setting of ['passwordSavingEnabled', 'autofillAddressEnabled', 'autofillCreditCardEnabled']) {
    services[setting] = {};
    for (const action of ['get', 'set', 'clear']) {
      services[setting][action] = (details, callback) => reply((async () => {
        if (details?.incognito || (details?.scope && details.scope !== 'regular')) return false;
        const result = await call('privacy', {setting, action, value: details?.value});
        return action === 'get' || result !== true ? result : undefined;
      })(), callback);
    }
  }
  if (!runtime.getManifest().permissions?.includes('privacy')) {
    try { Object.defineProperty(chrome, 'privacy', {value: {services}, configurable: true}); }
    catch { /* Leave a native, non-configurable binding intact. */ }
  }
})();
