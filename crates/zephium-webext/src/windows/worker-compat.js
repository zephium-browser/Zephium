// WebView2 lacks a browser window broker for worker-initiated background
// creation. Resolve the Shell-created controller back to a real Chromium tab.
(() => {
  // The worker's `chrome` global can be replaced later (Proton Pass does);
  // keep the native objects seen at load time.
  const tabs = chrome.tabs;
  const runtime = chrome.runtime;
  if (!tabs?.create || !tabs.onCreated || !runtime) return;
  const create = tabs.create;
  const pending = [];
  const normalize = value => {
    if (typeof value !== 'string' || !value) return null;
    try { return new URL(value, runtime.getURL('/')).href; } catch { return null; }
  };
  // A freshly created tab may still report about:blank (its real URL lands
  // a moment later via tabs.update). Treat
  // that as unknown until the tab can confirm the requested navigation.
  const knownUrl = value => {
    const url = normalize(value);
    return url === 'about:blank' ? null : url;
  };
  // WebView2's tabs.create callback may never fire even though the tab was
  // created (its onCreated event arrives). The old shim waited for BOTH the
  // callback and the event, so every extension tab creation timed out after
  // 15s. Match the event first (a user-created tab with a different known
  // URL is never returned), then confirm it with tabs.get.
  const seenTabs = new Set();
  const remember = id => {
    seenTabs.add(id);
    for (const request of pending) request.beforeIds.add(id);
    if (seenTabs.size > 64) seenTabs.delete(seenTabs.values().next().value);
  };
  // Mirror only the tab IDs explicitly passed to tabs.group.
  const groups = new Map(); // groupId -> {id,title,color,tabIds:Set,windowId}
  const tabGroup = new Map(); // tabId -> groupId
  let nextGroupId = 1;
  const getOrCreateGroup = (windowId, title) => {
    const name = typeof title === 'string' && title ? title : null;
    if (name) {
      for (const g of groups.values())
        if (g.title === name && (windowId === undefined || g.windowId === windowId)) return g.id;
    }
    const id = nextGroupId++;
    groups.set(id, {id, title: name || '', color: 'grey',
      tabIds: new Set(), windowId: windowId ?? 0});
    return id;
  };
  const stampGroup = tab => {
    if (!tab || !Number.isInteger(tab.id)) return tab;
    const gid = tabGroup.get(tab.id);
    if (gid !== undefined && groups.has(gid)) tab.groupId = gid;
    return tab;
  };
  const groupResult = g => ({id: g.id, title: g.title, color: g.color,
    windowId: g.windowId, collapsed: !!g.collapsed});
  const installTabGroups = () => {
    const granted = runtime.getManifest?.().permissions?.includes('tabGroups');
    if (!chrome.tabGroups && granted) chrome.tabGroups = {};
    const tg = chrome.tabGroups;
    if (!tg) return;
    const wrap = (obj, name, fn) => {
      const orig = obj?.[name];
      if (typeof orig !== 'function' && !granted) return;
      obj[name] = function (...args) {
        const cb = typeof args[args.length - 1] === 'function' ? args.pop() : null;
        let result, error;
        try { result = fn(...args); } catch (e) { error = e; }
        if (error) {
          if (cb) {
            const d = Object.getOwnPropertyDescriptor(runtime, 'lastError');
            try { Object.defineProperty(runtime, 'lastError', {configurable: true, value: {message: error.message}}); cb(); }
            finally { if (d) Object.defineProperty(runtime, 'lastError', d); else delete runtime.lastError; }
            return undefined;
          }
          return Promise.reject(error);
        }
        if (cb) { cb(result); return undefined; }
        return Promise.resolve(result);
      };
    };
    wrap(tg, 'get', id => {
      const g = groups.get(id);
      if (!g) throw new Error(`No tab group with id: ${id}.`);
      return groupResult(g);
    });
    wrap(tg, 'query', (query = {}) => [...groups.values()]
      .filter(g => (query.windowId === undefined || g.windowId === query.windowId) &&
        (query.title === undefined || g.title === query.title) &&
        (query.color === undefined || g.color === query.color))
      .map(groupResult));
    wrap(tg, 'update', (id, props = {}) => {
      const g = groups.get(id);
      if (!g) throw new Error(`No tab group with id: ${id}.`);
      if (typeof props.title === 'string') g.title = props.title;
      if (typeof props.color === 'string') g.color = props.color;
      if (props.collapsed !== undefined) g.collapsed = !!props.collapsed;
      return groupResult(g);
    });
    wrap(tg, 'remove', id => {
      const g = groups.get(id);
      if (!g) throw new Error(`No tab group with id: ${id}.`);
      for (const t of g.tabIds) tabGroup.delete(t);
      groups.delete(id);
      return undefined;
    });
    tg.onCreated = tg.onCreated || {addListener: () => {}, removeListener: () => {}};
    tg.onUpdated = tg.onUpdated || {addListener: () => {}, removeListener: () => {}};
    tg.onRemoved = tg.onRemoved || {addListener: () => {}, removeListener: () => {}};
  };
  const installTabsGroup = () => {
    tabs.group = function (options, callback) {
      const promise = (async () => {
        const ids = [options?.tabIds].flat().filter(Number.isInteger);
        let gid = options?.groupId;
        if (!Number.isInteger(gid) || !groups.has(gid)) {
          gid = getOrCreateGroup(options?.createProperties?.windowId, options?.title);
        }
        const g = groups.get(gid);
        for (const id of ids) {
          const prev = tabGroup.get(id);
          if (prev !== undefined && groups.has(prev)) groups.get(prev).tabIds.delete(id);
          tabGroup.set(id, gid);
          g.tabIds.add(id);
          if (g.windowId === undefined || g.windowId === 0) {
            try { const t = await tabs.get(id); if (Number.isInteger(t?.windowId)) g.windowId = t.windowId; } catch {}
          }
        }
        return gid;
      })();
      if (typeof callback !== 'function') return promise;
      promise.then(v => callback(v), () => callback());
      return undefined;
    };
  };
  installTabGroups();
  installTabsGroup();
  // Stamp groupId onto tab objects the extension reads back.
  const stampReads = (native, stamp) => function (...args) {
    const callback = args.at(-1);
    if (typeof callback === 'function') {
      args[args.length - 1] = value => callback(stamp(value));
      return Reflect.apply(native, this, args);
    }
    const result = Reflect.apply(native, this, args);
    return result?.then ? result.then(stamp) : stamp(result);
  };
  const origGet = tabs.get;
  if (typeof origGet === 'function') tabs.get = stampReads(origGet, stampGroup);
  const origQuery = tabs.query;
  if (typeof origQuery === 'function')
    tabs.query = stampReads(origQuery, list => Array.isArray(list) ? list.map(stampGroup) : list);
  const origUngroup = tabs.ungroup;
  if (typeof origUngroup === 'function') {
    tabs.ungroup = function (options, callback) {
      const ids = [options?.tabIds ?? options].flat().filter(Number.isInteger);
      for (const id of ids) {
        const gid = tabGroup.get(id);
        if (gid !== undefined) { groups.get(gid)?.tabIds.delete(id); tabGroup.delete(id); }
      }
      const r = Reflect.apply(origUngroup, this, [options, callback]);
      return r?.then ? r.then(() => undefined) : r;
    };
  }
  const owned = new Map();
  const canBroker = runtime.getManifest?.().permissions?.includes('tabs') && runtime.sendMessage;
  const broker = async (op, url, owner) => {
    const result = await runtime.sendMessage({__zephiumWorkerTab: true, op, url, owner});
    if (!result || result.error) throw new Error(result?.error || 'Worker tab request denied');
    return result;
  };
  const debuggerApi = chrome.debugger;
  const createBackground = async url => {
    const before = new Map((await origQuery.call(tabs, {})).map(t => [t.id, t.windowId]));
    const {windowId, target, owner, adoptedSpare} = await broker('create', url);
    // A prewarmed WebView2 controller already has a Chromium tab. Only the
    // engine can attest its adoption by this newly created logical item.
    const eligible = tab => Number.isInteger(tab?.id) && Number.isInteger(tab.windowId) &&
      !owned.has(tab.id) && (!before.has(tab.id) ||
        (adoptedSpare === true && tab.windowId === windowId && before.get(tab.id) === windowId));
    if (!Number.isSafeInteger(owner)) throw new Error('Missing tab ownership');
    try {
      if (!Number.isInteger(windowId) && !target) throw new Error('Created tab has no WebView2 controller');
      // WebView2 registers a controller asynchronously. Its CDP window id
      // identifies the controller, even before an initial navigation commits.
      for (let attempt = 0; attempt < 50; attempt++) {
        const list = await origQuery.call(tabs, {});
        let matches = list.filter(t => Number.isInteger(windowId) && t.windowId === windowId);
        if (target && debuggerApi?.getTargets && (matches.length !== 1 || !eligible(matches[0]))) {
          const targets = await debuggerApi.getTargets();
          const id = targets.find(t => t.id === target)?.tabId;
          if (Number.isInteger(id) && !before.has(id)) matches = [await origGet.call(tabs, id)];
        }
        if (matches.length === 1 && eligible(matches[0])) {
          const tab = matches[0];
          owned.set(tab.id, owner);
          remember(tab.id);
          return tab;
        }
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      throw new Error('Shell window missing from native tabs.query');
    } catch (error) {
      await broker('close', undefined, owner).catch(() => {});
      throw error;
    }
  };
  const update = tabs.update;
  if (typeof update === 'function') {
    tabs.update = function (id, properties, callback) {
      if (!owned.has(id) || !properties?.url || Object.keys(properties).some(k => k !== 'url'))
        return Reflect.apply(update, this, arguments);
      return deliver(broker('navigate', properties.url, owned.get(id)).then(() => tabs.get(id)), callback);
    };
  }
  const forgetTab = id => {
    owned.delete(id);
    seenTabs.delete(id);
    awaitingUrl.delete(id);
    for (const request of pending) request.events.delete(id);
    groups.get(tabGroup.get(id))?.tabIds.delete(id);
    tabGroup.delete(id);
  };
  tabs.onRemoved?.addListener(forgetTab);
  const origRemove = tabs.remove;
  if (typeof origRemove === 'function') {
    tabs.remove = function (...args) {
      const ids = [args[0]].flat();
      if (ids.length && ids.every(id => owned.has(id))) {
        // Leave capacity for other worker requests while closing a batch.
        const owners = new Map(ids.map(id => [id, owned.get(id)]));
        const done = (async () => {
          for (const [id, owner] of owners) {
            await broker('close', undefined, owner);
            if (owned.get(id) === owner) forgetTab(id);
          }
        })();
        return deliver(done, args[1]);
      }
      if (tabs.onRemoved) return Reflect.apply(origRemove, this, args);
      const callback = args[1];
      if (typeof callback === 'function') {
        args[1] = () => {
          if (!runtime.lastError) ids.forEach(forgetTab);
          callback();
        };
        return Reflect.apply(origRemove, this, args);
      }
      const result = Reflect.apply(origRemove, this, args);
      return result?.then ? result.then(() => ids.forEach(forgetTab)) : result;
    };
  }
  tabs.onCreated.addListener(tab => {
    if (!Number.isInteger(tab?.id)) return;
    remember(tab.id);
  });
  const awaitingUrl = new Map();
  const onUpdated = (id, change, tab) => {
    const candidates = awaitingUrl.get(id);
    const url = knownUrl(change.url || tab?.pendingUrl || tab?.url);
    if (!candidates || !url || tab?.id !== id) return;
    awaitingUrl.delete(id);
    offerTab(candidates, tab, url, true);
  };
  const onCreated = async tab => {
    if (!Number.isInteger(tab?.id)) return;
    let url = knownUrl(tab.pendingUrl || tab.url);
    const candidates = pending.filter(request => !request.tab);
    if (!url && !candidates.some(request => !knownUrl(request.url))) {
      awaitingUrl.set(tab.id, candidates);
      // A blank event alone cannot identify a requested navigation.
      try {
        const current = await tabs.get(tab.id);
        if (current?.id !== tab.id) return;
        url = knownUrl(current.pendingUrl || current.url);
        if (!url) return;
        if (!awaitingUrl.delete(tab.id)) return;
        tab = current;
      } catch { return; }
    }
    offerTab(candidates, tab, url, false);
  };
  function offerTab(candidates, tab, url, confirmed) {
    if (pending.some(r => r.events.has(tab.id))) return;
    const matches = candidates.filter(r => !r.settled && !r.tab && !r.claimed.has(tab.id) && knownUrl(r.url) === url);
    const request = matches.find(r => !r.events.size) || matches[0];
    if (!request) return;
    request.events.set(tab.id, {tab, confirmed});
    if (request.nativeDone) request.acceptEvent();
    else request.grace ??= setTimeout(request.acceptEvent, 150);
  }
  function deliver(promise, callback) {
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
  }
  tabs.create = function (properties, callback) {
    const target = properties?.url ?? 'about:blank';
    if (canBroker && properties?.active === false &&
        (target === 'about:blank' || /^https?:\/\//i.test(target)) &&
        Object.keys(properties).every(key => ['active', 'url', 'windowId'].includes(key))) {
      return deliver(createBackground(target), callback);
    }
    const promise = new Promise((resolve, reject) => {
      const request = {url: normalize(properties?.url), tab: null, nativeDone: false, finish: null, settled: false, remove: null, reject: null};
      // WebView2 sometimes omits the callback. Give an explicit native ID
      // priority before using a single unclaimed event as a fallback.
      request.events = new Map();
      request.claimed = new Set();
      request.acceptEvent = () => {
        clearTimeout(request.grace);
        request.grace = null;
        if (request.settled || !request.events.size) return;
        if (request.events.size > 1) {
          remove();
          reject(new Error('Native tab creation is ambiguous'));
          return;
        }
        const {tab, confirmed} = request.events.values().next().value;
        request.tab = tab;
        request.finish(confirmed);
      };
      const remove = () => {
        if (request.settled) return;
        request.settled = true;
        clearTimeout(timer);
        clearTimeout(request.grace);
        const index = pending.indexOf(request);
        if (index !== -1) pending.splice(index, 1);
        for (const [id, candidates] of awaitingUrl) {
          if (candidates.every(r => r.settled)) awaitingUrl.delete(id);
        }
        if (!pending.length) {
          tabs.onCreated.removeListener(onCreated);
          tabs.onUpdated?.removeListener(onUpdated);
        }
      };
      request.remove = remove; request.reject = reject;
      request.finish = async (confirmed = false) => {
        if (!request.tab) return;
        const tab = request.tab;
        remove();
        // Prefer the native result when it arrived with the callback;
        // otherwise confirm the event tab still exists via tabs.get.
        if (confirmed || request.nativeDone) return resolve(tab);
        try { resolve(await tabs.get(tab.id)); }
        catch { resolve(tab); }
      };
      const timer = setTimeout(() => {
        // Recover a missed event only from a matching live tab.
        (async () => {
          let tab = null;
          if (request.hasBaseline) {
            try {
              const all = await Reflect.apply(origQuery, tabs, [{}]);
              const wanted = request.url || 'about:blank';
              if (request.settled) return;
              const matches = all.filter(t => Number.isInteger(t.id) && !request.beforeIds.has(t.id) &&
                normalize(t.pendingUrl || t.url) === wanted);
              if (matches.length === 1) {
                tab = matches[0];
                remember(tab.id);
              }
            } catch { /* fall through to timeout below */ }
          }
          if (request.settled) return;
          if (tab) { request.tab = tab; request.finish(); }
          else { remove(); reject(new Error('Native tab creation timed out')); }
        })();
      }, 15000);
      if (!pending.length) {
        tabs.onCreated.addListener(onCreated);
        tabs.onUpdated?.addListener(onUpdated);
      }
      pending.push(request);
      request.beforeIds = new Set(seenTabs);
      // The worker may start after existing tabs opened. Only allow query
      // recovery if a snapshot taken before native creation succeeds.
      if (typeof origQuery === 'function') {
        try {
          Promise.resolve(origQuery.call(tabs, {})).then(all => {
            if (request.settled || !Array.isArray(all)) return;
            for (const tab of all) request.beforeIds.add(tab.id);
            request.hasBaseline = true;
          }).catch(() => {});
        } catch { /* Events and the native callback still work. */ }
      }
      try {
        Reflect.apply(create, this, [properties, tab => {
          const error = runtime.lastError;
          if (error) { remove(); reject(new Error(error.message)); return; }
          request.nativeDone = true;
          if (Number.isInteger(tab?.id)) {
            for (const other of pending) {
              other.claimed.add(tab.id);
              other.events.delete(tab.id);
            }
            awaitingUrl.delete(tab.id);
            request.tab = tab;
            remember(tab.id);
          }
          if (request.tab) request.finish();
          else request.acceptEvent();
        }]);
      } catch (error) { remove(); reject(error); }
    });
    return deliver(promise, callback);
  };
})();

// WebView2 may resolve windows.create/getLastFocused without a window object
// (or without tabs). Extensions read w.tabs[0] / w.id, so rebuild the window
// from the native tab when Chromium's shape is missing. Native ownership and
// tab creation stay native; this only shapes the result.
(() => {
  const runtime = chrome.runtime;
  const windows = chrome.windows;
  const tabs = chrome.tabs;
  if (!windows?.create || !windows.getLastFocused || !tabs?.query || !tabs?.onCreated) return;
  const nativeCreate = windows.create;
  const nativeLastFocused = windows.getLastFocused;
  const complete = async (win, tab) => {
    if (win && Array.isArray(win.tabs) && win.tabs.length) {
      if (!Number.isInteger(win.id) && Number.isInteger(tab?.windowId)) win.id = tab.windowId;
      return win;
    }
    const windowId = Number.isInteger(win?.id) ? win.id : tab?.windowId;
    let all = [];
    try { all = await tabs.query({}); } catch { all = []; }
    if (Number.isInteger(windowId)) all = all.filter(t => t.windowId === windowId);
    if (tab && Number.isInteger(tab.id) && !all.some(t => t.id === tab.id)) all = [tab, ...all];
    return {...(win || {}), id: windowId, focused: win?.focused ?? false,
      type: win?.type || 'normal', tabs: all};
  };
  const callNative = (fn, thisArg, args) => new Promise((resolve, reject) => {
    let settled = false;
    const done = (value, error) => {
      if (settled) return; settled = true;
      if (error) reject(error); else resolve(value);
    };
    try {
      const returned = Reflect.apply(fn, thisArg, [...args, value => {
        const error = runtime?.lastError;
        done(value, error ? new Error(error.message) : null);
      }]);
      if (returned && typeof returned.then === 'function')
        returned.then(value => done(value), error => done(undefined, error));
    } catch (error) { reject(error); }
  });
  const deliverWindow = (promise, callback) => {
    if (typeof callback !== 'function') return promise;
    promise.then(value => callback(value), error => {
      const descriptor = runtime && Object.getOwnPropertyDescriptor(runtime, 'lastError');
      try {
        if (runtime) Object.defineProperty(runtime, 'lastError', {configurable: true, value: {message: error.message}});
        callback();
      } finally {
        if (!runtime) return;
        if (descriptor) Object.defineProperty(runtime, 'lastError', descriptor);
        else delete runtime.lastError;
      }
    });
    return undefined;
  };
  windows.create = function (properties, callback) {
    if (typeof properties === 'function') {
      callback = properties;
      properties = {};
    }
    const promise = (async () => {
      const urls = [properties?.url].flat().map(normalizeUrl).filter(Boolean);
      let resolveTab, timer;
      const tabSeen = new Promise(resolve => resolveTab = resolve);
      const blankTabs = new Map();
      const updated = (id, change, tab) => {
        if (!blankTabs.has(id) || tab?.id !== id || tab.windowId !== blankTabs.get(id)) return;
        const url = normalizeUrl(change.url || tab.pendingUrl || tab.url);
        if (!url || url === 'about:blank') return;
        blankTabs.delete(id);
        if (urls.includes(url)) resolveTab(tab);
      };
      const listener = tab => {
        if (!Number.isInteger(tab?.windowId) || !Number.isInteger(tab.id)) return;
        const url = normalizeUrl(tab.pendingUrl || tab.url);
        if (urls.length && !urls.includes(url)) {
          if (!url || url === 'about:blank') blankTabs.set(tab.id, tab.windowId);
          return;
        }
        resolveTab(tab);
      };
      tabs.onCreated.addListener(listener);
      tabs.onUpdated?.addListener(updated);
      const cleanup = () => {
        tabs.onCreated.removeListener(listener);
        tabs.onUpdated?.removeListener(updated);
      };
      try {
        const created = await callNative(nativeCreate, this, [properties]);
        if (created && Array.isArray(created.tabs) && created.tabs.length)
          return complete(created, created.tabs[0]);
        // Only a native window ID can scope a query. A URL alone can
        // also identify a tab the user already had open.
        if (Number.isInteger(created?.id)) return complete(created, null);
        const timeout = new Promise(resolve => { timer = setTimeout(() => resolve(null), 3000); });
        const tab = await Promise.race([tabSeen, timeout]);
        if (!tab) throw new Error('Native window creation timed out');
        return complete({...created, id: tab.windowId}, tab);
      } finally {
        clearTimeout(timer);
        cleanup();
      }
    })();
    return deliverWindow(promise, callback);
  };
  windows.getLastFocused = function (options, callback) {
    if (typeof options === 'function') {
      callback = options;
      options = {};
    }
    const promise = (async () => {
      const focused = await callNative(nativeLastFocused, this, [options]);
      if (focused && Array.isArray(focused.tabs) && focused.tabs.length && Number.isInteger(focused.id))
        return complete(focused, focused.tabs.find(t => t.active) || focused.tabs[0]);
      // No usable native window: synthesize one from the focused window's tabs.
      const windowId = Number.isInteger(focused?.id) ? focused.id : (await focusedWindowId());
      if (!Number.isInteger(windowId)) return null;
      return complete({id: windowId, focused: true, type: 'normal'}, null);
    })();
    return deliverWindow(promise, callback);
  };
  const urlBase = () => { try { return runtime?.getURL('/'); } catch { return undefined; } };
  function normalizeUrl(value) {
    if (typeof value !== 'string' || !value) return null;
    try { return new URL(value, urlBase()).href; } catch { return null; }
  }
  async function focusedWindowId() {
    try {
      const all = await tabs.query({active: true, lastFocusedWindow: true});
      const ids = new Set(all.filter(tab => tab.active).map(tab => tab.windowId));
      const [id] = ids;
      return ids.size === 1 && Number.isInteger(id) && id >= 0 ? id : null;
    } catch { return null; }
  }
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
