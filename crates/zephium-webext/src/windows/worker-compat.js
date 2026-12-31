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
  // a moment later via tabs.update, which the shim does not track). Treat
  // that as "URL not yet known": it may match any pending request, while a
  // known different URL never does.
  const knownUrl = value => {
    const url = normalize(value);
    return url === 'about:blank' ? null : url;
  };
  // Extension-internal pages (the windows host itself) are never the tab a
  // tabs.create asked for, even though WebView2 lists them in tabs.query.
  const isWebTab = t => {
    const u = t?.pendingUrl || t?.url || '';
    return typeof u === 'string' && (u.startsWith('http://') || u.startsWith('https://'));
  };
  // WebView2's tabs.create callback may never fire even though the tab was
  // created (its onCreated event arrives). The old shim waited for BOTH the
  // callback and the event, so every extension tab creation timed out after
  // 15s. Match the event first (a user-created tab with a different known
  // URL is never returned), then confirm it with tabs.get.
  const seenTabs = new Map();
  const windowTabs = new Map();
  // WebView2 has no chrome.tabGroups and its tabs carry no groupId, so an
  // extension that groups its own tabs (tests, agents) gets nothing back.
  // Keep a worker-local mirror: a tab created through THIS extension's
  // tabs.create (recorded in the onCreated handler below) can be grouped;
  // the user's own tabs are never captured by URL matching.
  const groups = new Map(); // groupId -> {id,title,color,tabIds:Set,windowId}
  const tabGroup = new Map(); // tabId -> groupId
  let nextGroupId = 1;
  const GROUP_TAB_TTL_MS = 30000;
  const groupTab = tab => {
    const seen = seenTabs.get(tab.id);
    if (!seen || seen.seenVia !== 'create') return;
    // Join the caller's pending group request when there is one; never
    // invent a group for a tab nobody asked to group.
    const gid = pendingGroupFor(tab);
    if (gid === null) return;
    const g = groups.get(gid);
    if (g) g.tabIds.add(tab.id);
    tabGroup.set(tab.id, gid);
  };
  const pendingGroups = [];
  const pendingGroupFor = tab => {
    for (const req of pendingGroups) {
      if (req.windowId !== undefined && tab.windowId !== undefined && req.windowId !== tab.windowId) continue;
      return req.groupId;
    }
    return null;
  };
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
  const groupOf = id => groups.get(tabGroup.get(id));
  const stampGroup = tab => {
    if (!tab || !Number.isInteger(tab.id)) return tab;
    const gid = tabGroup.get(tab.id);
    if (gid !== undefined && groups.has(gid)) tab.groupId = gid;
    return tab;
  };
  const groupResult = g => ({id: g.id, title: g.title, color: g.color,
    windowId: g.windowId, collapsed: false});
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
    const orig = tabs.group;
    // WebView2 exposes no tabs.group at all: install the mirror-only
    // version so extensions can group their own tabs (the native tab
    // itself is untouched; only the worker-local mirror records it).
    if (typeof orig !== 'function') {
      tabs.group = function (options, callback) {
        const promise = (async () => {
          const ids = [options?.tabIds].flat().filter(Number.isInteger);
          let gid = options?.groupId;
          if (!Number.isInteger(gid) || !groups.has(gid))
            gid = getOrCreateGroup(options?.createProperties?.windowId, options?.title);
          const g = groups.get(gid);
          for (const id of ids) {
            const prev = tabGroup.get(id);
            if (prev !== undefined && groups.has(prev)) groups.get(prev).tabIds.delete(id);
            tabGroup.set(id, gid);
            g.tabIds.add(id);
          }
          return gid;
        })();
        if (typeof callback !== 'function') return promise;
        promise.then(v => callback(v), () => callback());
        return undefined;
      };
      return;
    }
    tabs.group = function (options, callback) {
      const promise = (async () => {
        const ids = [options?.tabIds].flat().filter(Number.isInteger);
        let gid = options?.groupId;
        if (!Number.isInteger(gid) || !groups.has(gid)) {
          gid = getOrCreateGroup(options?.createProperties?.windowId, options?.title);
        }
        pendingGroups.push({groupId: gid, windowId: options?.createProperties?.windowId});
        // A tab created just before this call (the usual agent flow:
        // create, then group) joins the group even though its onCreated
        // already fired.
        for (const id of ids) {
          const seen = seenTabs.get(id);
          if (seen && Date.now() - seen.seenAt < GROUP_TAB_TTL_MS) {
            const g = groups.get(gid);
            if (g) { g.tabIds.add(id); tabGroup.set(id, gid); }
          }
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
  const origGet = tabs.get;
  if (typeof origGet === 'function') {
    tabs.get = function (...args) {
      const r = Reflect.apply(origGet, this, args);
      return r?.then ? r.then(t => stampGroup(t)) : stampGroup(r);
    };
  }
  const origQuery = tabs.query;
  if (typeof origQuery === 'function') {
    tabs.query = function (...args) {
      const r = Reflect.apply(origQuery, this, args);
      return r?.then ? r.then(list => Array.isArray(list) ? list.map(stampGroup) : list) : (Array.isArray(r) ? r.map(stampGroup) : r);
    };
  }
  const origUngroup = tabs.ungroup;
  if (typeof origUngroup === 'function') {
    tabs.ungroup = function (options, callback) {
      const ids = [options?.tabIds].flat().filter(Number.isInteger);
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
          seenTabs.set(tab.id, {...tab, seenAt: Date.now(), seenVia: 'create'});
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
  tabs.onRemoved?.addListener(id => owned.delete(id));
  const origRemove = tabs.remove;
  if (typeof origRemove === 'function') {
    tabs.remove = function (...args) {
      for (const id of [args[0]].flat().filter(Number.isInteger)) {
        const gid = tabGroup.get(id);
        if (gid !== undefined) { groups.get(gid)?.tabIds.delete(id); tabGroup.delete(id); }
        seenTabs.delete(id);
      }
      const ids = [args[0]].flat();
      if (ids.length && ids.every(id => owned.has(id))) {
        const done = Promise.all(ids.map(async id => {
          await broker('close', undefined, owned.get(id));
          owned.delete(id);
        })).then(() => undefined);
        return deliver(done, args[1]);
      }
      return Reflect.apply(origRemove, this, args);
    };
  }
  const recentTab = async url => {
    const now = Date.now();
    const wanted = url ? normalize(url) : null;
    for (const [id, tab] of [...seenTabs].reverse()) {
      if (now - tab.seenAt > 30000) { seenTabs.delete(id); continue; }
      const got = knownUrl(tab.pendingUrl || tab.url);
      // A tab whose URL is not yet known (about:blank at creation) matches
      // any request; a known different URL never matches.
      if (wanted && got && got !== wanted) continue;
      try { return await tabs.get(id); } catch { /* gone; keep looking */ }
    }
    return null;
  };
  tabs.onCreated.addListener(tab => {
    if (!Number.isInteger(tab?.id)) return;
    seenTabs.set(tab.id, {...tab, seenAt: Date.now()});
    if (seenTabs.size > 64) seenTabs.delete(seenTabs.keys().next().value);
  });
  const onCreated = tab => {
    if (!Number.isInteger(tab?.id)) return;
    seenTabs.set(tab.id, {...tab, seenAt: Date.now(), seenVia: 'create'});
    if (seenTabs.size > 64) seenTabs.delete(seenTabs.keys().next().value);
    groupTab(tab);
    if (tab.windowId !== undefined) {
      const key = String(tab.windowId);
      const byWindow = windowTabs.get(key) || new Map();
      byWindow.set(tab.id, {...tab, seenAt: Date.now()});
      windowTabs.set(key, byWindow);
    }
    const url = knownUrl(tab.pendingUrl || tab.url);
    const candidates = pending.filter(request => !request.tab);
    // A known mismatch may be a user-created tab: never return it merely
    // because it arrived first. FIFO is only for indistinguishable events.
    const request = (url && candidates.find(request => request.url === url)) ||
      candidates.find(request => !url || !request.url);
    if (request) {
      request.tab = tab;
      request.finish();
    }
  };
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
      const remove = () => {
        if (request.settled) return;
        request.settled = true;
        clearTimeout(timer);
        const index = pending.indexOf(request);
        if (index !== -1) pending.splice(index, 1);
        if (!pending.length) tabs.onCreated.removeListener(onCreated);
      };
      request.remove = remove; request.reject = reject;
      request.finish = async () => {
        if (!request.tab) {
          try { request.tab = await recentTab(request.url); } catch { /* fall through */ }
        }
        if (!request.tab) return;
        const tab = request.tab;
        remove();
        // Prefer the native result when it arrived with the callback;
        // otherwise confirm the event tab still exists via tabs.get.
        if (request.nativeDone) return resolve(tab);
        try { resolve(await tabs.get(tab.id)); }
        catch { resolve(tab); }
      };
      const timer = setTimeout(() => {
        // The callback never fired and no event settled the request:
        // fall back to recently seen tabs, then to a live tabs.query
        // (the tab may exist without any onCreated reaching this worker),
        // then give up.
        (async () => {
          let tab = null;
          try { tab = await recentTab(request.url); } catch { tab = null; }
          if (!tab && typeof origQuery === 'function') {
            try {
              const all = await Reflect.apply(origQuery, tabs, [{}]);
              const wanted = request.url;
              const fresh = all.filter(t => !request.beforeIds?.has(t.id));
              const match = (wanted && fresh.find(t => knownUrl(t.pendingUrl || t.url) === wanted))
                || fresh.filter(t => isWebTab(t) && !knownUrl(t.pendingUrl || t.url)).pop()
                || fresh.filter(isWebTab).pop();
              if (match && Number.isInteger(match.id)) {
                seenTabs.set(match.id, {...match, seenAt: Date.now(), seenVia: 'create'});
                tab = match;
              }
            } catch { /* fall through to timeout below */ }
          }
          if (request.settled) return;
          if (tab) { request.tab = tab; request.finish(); }
          else { remove(); reject(new Error('Native tab creation timed out')); }
        })();
      }, 15000);
      if (!pending.length) tabs.onCreated.addListener(onCreated);
      pending.push(request);
      request.beforeIds = new Set(seenTabs.keys());
      try {
        Reflect.apply(create, this, [properties, tab => {
          const error = runtime.lastError;
          if (error) { remove(); reject(new Error(error.message)); return; }
          request.nativeDone = true;
          if (Number.isInteger(tab?.id)) {
            request.tab = tab;
            seenTabs.set(tab.id, {...tab, seenAt: Date.now(), seenVia: 'create'});
          }
          request.finish();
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
        const error = chrome.runtime?.lastError;
        done(value, error ? new Error(error.message) : null);
      }]);
      if (returned && typeof returned.then === 'function')
        returned.then(value => done(value), error => done(undefined, error));
    } catch (error) { reject(error); }
  });
  windows.create = function (properties, callback) {
    const promise = (async () => {
      let created;
      // Await a native tab created by windows.create via the shared onCreated queue.
      let pendingTab = null, resolveTab;
      const tabSeen = new Promise(resolve => resolveTab = resolve);
      const listener = tab => { pendingTab = tab; resolveTab(tab); };
      tabs.onCreated.addListener(listener);
      const cleanup = () => tabs.onCreated.removeListener(listener);
      try {
        try { created = await callNative(nativeCreate, this, [properties]); }
        catch { created = undefined; }
        if (created && Array.isArray(created.tabs) && created.tabs.length)
          return complete(created, created.tabs[0]);
        const fromEvent = await Promise.race([tabSeen, new Promise(r => setTimeout(() => r(null), 3000))]);
        const tab = fromEvent || pendingTab;
        if (tab) return complete({id: tab.windowId, ...(created || {})}, tab);
        // Fall back to the newest tab matching the requested URL.
        const url = normalizeUrl(properties?.url);
        let all = [];
        try { all = await tabs.query({}); } catch { all = []; }
        const match = (url && all.find(t => normalizeUrl(t.pendingUrl || t.url) === url)) || all[all.length - 1];
        if (match) return complete(created, match);
        if (created) return complete(created, null);
        throw new Error('Native window creation timed out');
      } finally { cleanup(); }
    })();
    if (typeof callback !== 'function') return promise;
    promise.then(value => callback(value), error => {
      const runtime = chrome.runtime;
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
  windows.getLastFocused = function (options, callback) {
    const promise = (async () => {
      let focused;
      try { focused = await callNative(nativeLastFocused, this, [options]); }
      catch { focused = undefined; }
      if (focused && Array.isArray(focused.tabs) && focused.tabs.length && Number.isInteger(focused.id))
        return complete(focused, focused.tabs.find(t => t.active) || focused.tabs[0]);
      // No usable native window: synthesize one from the focused window's tabs.
      const windowId = Number.isInteger(focused?.id) ? focused.id : (await focusedWindowId());
      if (!Number.isInteger(windowId)) return null;
      return complete({id: windowId, focused: true, type: 'normal'}, null);
    })();
    if (typeof callback !== 'function') return promise;
    promise.then(value => callback(value), error => {
      const runtime = chrome.runtime;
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
  const urlBase = () => { try { return chrome.runtime?.getURL('/'); } catch { return undefined; } };
  function normalizeUrl(value) {
    if (typeof value !== 'string' || !value) return null;
    try { return new URL(value, urlBase()).href; } catch { return null; }
  }
  async function focusedWindowId() {
    try {
      const all = await tabs.query({active: true});
      const tab = all.find(t => t.active);
      return Number.isInteger(tab?.windowId) ? tab.windowId : null;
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
