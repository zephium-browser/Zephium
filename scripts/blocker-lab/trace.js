// LAB_TRACE only. Main document, no requests, no page strings in the result.
(() => {
  if (window !== top || location.protocol !== 'https:') return;
  const host = location.hostname;
  const watch = host === 'www.youtube.com' && location.pathname === '/watch';
  const fox = host === 'www.foxnews.com';
  const msn = host === 'www.msn.com';
  const paper = host === 'www.lemonde.fr';
  if (!(watch || fox || msn || paper)) return;

  const now = performance.now.bind(performance);
  const rows = [], limit = fox ? 1024 : 192;
  let done = false, first = true, snapshot = () => {}, stop = () => {};
  const record = (key, ...fields) => {
    if (done || rows.length >= limit) return;
    if (rows.length === limit - 1) rows.push(['cut', Math.round(now())]);
    else rows.push([key, Math.round(now()), ...fields]);
  };
  const mask = flags => flags.reduce((n, flag, i) => flag ? n | (1 << i) : n, 0);
  const guard = fn => (...args) => { try { return fn(...args); } catch {} };
  const listen = (type, fn) => window.addEventListener(type, guard(fn), true);
  const finish = () => {
    if (done) return;
    done = true;
    stop();
    resources?.disconnect();
  };
  let resources;
  Object.defineProperty(window, '__labTrace', {value(final) {
    if (!done && (first || final)) guard(snapshot)();
    first = false;
    if (final) finish();
    return final ? rows : 1;
  }});
  record('start');
  listen('DOMContentLoaded', () => record('dom'));
  listen('load', e => { if (e.target === document) record('load'); });
  listen('pagehide', finish);
  setTimeout(finish, watch ? 32000 : 16000);

  // The player can clear the Resource Timing buffer before the last picture.
  // Keep the first requests, including their start and end, as they finish.
  if (watch || msn) guard(() => {
    let remaining = 48;
    resources = new PerformanceObserver(list => {
      for (const r of list.getEntries().slice(0, 512)) {
        if (!remaining || done) return;
        if (r.name.length > 32768 || !r.name.startsWith('https://')) continue;
        const {hostname, pathname: p} = new URL(r.name);
        let kind = 0;
        if (watch) {
          if (p === '/youtubei/v1/player') kind = 1;
          else if (p === '/videoplayback' && hostname.endsWith('.googlevideo.com')) kind = 2;
          else if (p.endsWith('/base.js')) kind = 3;
          else if (p === '/youtubei/v1/next') kind = 4;
        } else if (p.includes('/mestripewc/default/config')) kind = 5;
        else if (p.includes('/config')) kind = 6;
        else if (p.includes('/feed/')) kind = 7;
        if (!kind) continue;
        remaining--;
        record('request', kind, Math.round(r.startTime), Math.round(r.responseEnd),
          ['fetch', 'xmlhttprequest', 'video', 'script'].indexOf(r.initiatorType) + 1);
      }
    });
    resources.observe({entryTypes: ['resource']});
  })();

  if (watch) {
    const markers = ['lactmilli', 'oaeb', 'channel', 'yahi', 'inline'];
    const media = ['play', 'waiting', 'emptied', 'loadstart', 'loadedmetadata',
      'loadeddata', 'canplay', 'playing', 'stalled', 'error'];
    let last, attached, timer;
    const player = () => document.getElementById('movie_player');
    const sample = guard(() => {
      if (done) return;
      const p = player();
      const ua = window.ytcfg?.get?.('INNERTUBE_CONTEXT')?.client?.userAgent;
      const marker = typeof ua === 'string' && ua.length < 2048
        ? markers.findIndex(m => ua.includes('; ' + m + ')')) + 1 : 0;
      const video = p?.querySelector('video');
      const response = p?.getPlayerResponse?.();
      const tag = response?.playbackTracking?.videostatsPlaybackUrl?.baseUrl;
      const stats = p?.getStatsForNerds?.();
      const flags = mask([p, video, video && !video.paused, p?.getVideoData?.()?.video_id,
        response, typeof tag === 'string' && tag.includes('reloadxhr'),
        stats?.buffer_health_seconds === '0.00 s', stats?.resolution === '0x0',
        stats?.debug_info?.startsWith('SSAP, AD'), response?.playabilityStatus?.status === 'UNPLAYABLE',
        p?.classList.contains('ad-showing'), video?.buffered.length, document.hidden]);
      const state = [-1, 0, 1, 2, 3, 5].indexOf(p?.getPlayerState?.()) + 1;
      const values = [marker, state, flags, video?.readyState ?? 0];
      if (!last || values.some((v,i) => v !== last[i])) {
        record('player', ...values);
        last = values;
      }
      if (video?.currentTime > 0.1 && !video.paused && video.readyState >= 2) clearInterval(timer);
      if (p && attached !== p && typeof p.loadVideoById === 'function') {
        attached = p;
        p.addEventListener('onSnackbarMessage', () => { record('snackbar'); sample(); });
        const load = p.loadVideoById;
        p.loadVideoById = new Proxy(load, { apply(target, owner, args) {
          record('reload');
          sample();
          return Reflect.apply(target, owner, args);
        }});
      }
    });
    for (const [i, type] of media.entries()) listen(type, e => {
      if (done || e.target?.tagName !== 'VIDEO' || !player()?.contains(e.target)) return;
      record('media', i + 1, e.target.readyState);
      sample();
    });
    timer = setInterval(sample, 50);
    stop = () => clearInterval(timer);
    return;
  }

  if (fox) {
    const domains = new Map(/*hosts*/);
    function source(address) {
      if (!address || address.length > 8192 || !address.startsWith('https://')) return 0;
      const {hostname: h, pathname: p} = new URL(address);
      const parts = h.split('.');
      const line = domains.get(h) || domains.get(parts.slice(-2).join('.'));
      if (line) return line;
      if (h === 'global.fncstatic.com' && p.endsWith('/ads.js')) return 1;
      if (p.endsWith('/apstag.js')) return 2;
      if (p.endsWith('/publisher.js')) return 3;
      if (p.endsWith('/adsbygoogle.js')) return 4;
      if (p.endsWith('/gpt.js')) return 5;
      if (p.endsWith('/metrics.js')) return 6;
      if (p.endsWith('/VisitorAPI.js')) return 7;
      if (p.endsWith('/analytics.js')) return 8;
      if (p.includes('/ima3')) return 9;
      if (p.includes('prebid')) return 10;
      if (p.includes('admiral')) return 11;
      if (p.endsWith('/ads.js')) return 12;
      return 13 + ['googletagmanager.com','googlesyndication.com','doubleclick.net',
        'amazon-adsystem.com','fncstatic.com','foxnews.com','fox.com','adnxs.com',
        'adobedtm.com','omtrdc.net','demdex.net','scorecardresearch.com',
        'googletagservices.com','google-analytics.com','criteo.net','adsafeprotected.com']
        .findIndex(domain => h === domain || h.endsWith('.' + domain)) + 1;
    }
    // Compare paths, never queries, fragments, credentials or page text.
    // Timing entries alone don't establish success for opaque responses.
    const endpoint = (event, address, kind) => {
      if (!address || address.length > 8192 || !address.startsWith('https://')) return;
      const {host, pathname} = new URL(address);
      let h = 2166136261;
      for (const c of host + pathname) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
      record(event, h >>> 16, h & 65535, kind, source(address));
    };
    guard(() => {
      resources = new PerformanceObserver(list => {
        for (const r of list.getEntries().slice(0,512)) {
          if (done || rows.length >= limit) break;
          endpoint('timing', r.name, ['script','img','link','fetch','xmlhttprequest'].indexOf(r.initiatorType) + 1);
        }
      });
      resources.observe({entryTypes: ['resource']});
    })();
    for (const type of ['load','error']) document.addEventListener?.(type, guard(e => {
      if (!e.isTrusted || done || rows.length >= limit) return;
      const el = e.target;
      endpoint(type === 'load' ? 'loaded' : 'miss', el.currentSrc || el.src || el.href,
        el instanceof HTMLScriptElement ? 1 : el instanceof HTMLImageElement ? 2 : 3);
    }), true);
    const names = ['admrlWpJsonP','admiral','__apNoHold','Taplytics','googletag','apstag',
      'adsbygoogle','dataLayer','Visitor','s_gi','s','_satellite','pbjs','ga','adBlockDetected'];
    let last, budget = 1024;
    const globals = () => {
      const flags = mask(names.map(name => Object.hasOwn(window, name)));
      if (flags !== last) record('globals', last = flags);
    };
    const handler = Function.prototype.toString;
    const signature = fn => {
      if (typeof fn !== 'function') return 0;
      const text = Reflect.apply(handler, fn, []);
      if (text.length > 65536) return 0;
      const compact = text.replace(/,\s+/g, ',');
      return mask([compact.includes(',G=null),clearTimeout(K),!'),
        text.includes('clearTimeout'), /admiral|admrl|__apNoHold/i.test(text), /adblock/i.test(text),
        /,[$a-zA-Z]=null\),clearTimeout\([$a-zA-Z]\),!/.test(compact)]);
    };
    const targets = new WeakMap();
    // Identify parser scripts still executing even when their text is
    // removed by the next MutationObserver delivery.
    function initiator() {
      const current = document.currentScript;
      if (!current) return 0;
      if (current.src) return source(current.src);
      const child = current.firstChild;
      const text = child?.length <= 262144 ? child.data : '';
      return 100 + mask([text.includes('__apNoHold'), text.includes('document.referrer.indexOf'),
        /admiral|admrl/i.test(text), text.includes('clearTimeout'),
        text.includes('adblockerDisabled'), /typeof [a-z]\.unshift/.test(text)]);
    }
    function observe(owner, key, inspect) {
      const check = guard(inspect);
      owner[key] = new Proxy(owner[key], {apply(target, self, args) {
        if (!done && budget > 0) check(self, ...args);
        return Reflect.apply(target, self, args);
      }});
    }
    observe(EventTarget.prototype, 'addEventListener', (el, type, fn) => {
      if (type !== 'load' && type !== 'error') return;
      budget--;
      if (!(el instanceof HTMLScriptElement || el instanceof HTMLImageElement)) return;
      const bits = signature(fn);
      targets.set(el, (targets.get(el) || 0) | (bits << (type === 'load' ? 0 : 5)));
      const origin = initiator();
      if (bits || origin > 100 || el instanceof HTMLScriptElement) record('listener', source(el.src), type === 'load' ? 1 : 2, bits, origin);
    });
    observe(window, 'setTimeout', (_, fn, delay) => {
      budget--;
      const bits = signature(fn);
      if (bits & 29) record('timeout', bits, Number.isInteger(delay) ? delay : 0, initiator());
    });
    for (const type of ['load','error']) listen(type, e => {
      if (!e.isTrusted || done) return;
      const el = e.target;
      if (el === window && type === 'error') {
        const msg = (e.message || '').slice(0,2048);
        const words = msg.split(/[^A-Za-z0-9_$]+/);
        record('error', source(e.filename), ['ReferenceError','TypeError','SyntaxError','Error']
          .indexOf(e.error?.name) + 1, mask(names.map(n => words.includes(n))),
          mask([/undefined/i.test(msg), /not a function/i.test(msg), /null/i.test(msg),
            /can't find variable|is not defined/i.test(msg), /script error/i.test(msg)]));
        record('location', Math.min(65535,e.lineno), Math.min(65535,e.colno));
      } else if (el instanceof HTMLScriptElement || type === 'error' || targets.get(el)) {
        record(type === 'error' ? 'failed' : 'script', source(el.currentSrc || el.src || el.href),
          el instanceof HTMLScriptElement ? 1 : el instanceof HTMLImageElement ? 2 : 3,
          targets.get(el) || 0, signature(el.onload) | (signature(el.onerror) << 5));
      }
      globals();
    });
    globals();
    const timer = setInterval(guard(globals), 100);
    stop = () => clearInterval(timer);
    snapshot = () => {
      globals();
      const center = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
      const child = center?.firstChild;
      record('wall', +(center?.tagName === 'IFRAME'), document.getElementsByTagName('iframe').length,
        +(child?.nodeType === 3 && child.length < 256 && /ad blocker|allow ads/i.test(child.data)));
    };
    return;
  }

  if (msn) {
    // Observe only JSON already being read by the page. No clone or extra fetch.
    const proto = Response.prototype;
    proto.json = new Proxy(proto.json, {apply(target, owner, args) {
      const result = Reflect.apply(target, owner, args);
      guard(() => {
        if (done || !owner.url.includes('/mestripewc/default/config')) return;
        result.then(guard(data => {
          const tiles = data?.properties?.tiles;
          if (!Array.isArray(tiles)) return record('config', 0);
          const sample = tiles.slice(0,128);
          record('config', 1, sample.length, sample.filter(t => t?.isAd).length,
            sample.filter(t => t && Object.hasOwn(t,'isAd')).length);
        }), () => record('config', 2));
      })();
      return result;
    }});
  }
  // Inspect the first and last photographed layouts. Search open shadow
  // trees separately because the document sheet cannot style their children.
  const selectors = msn ? [
    '.me-stripe-tile-content', '.me-stripe-title-subtitle', 'a[aria-label="Booking.com"]',
    'a[href*=".booking.com/"]', 'above-river-block', '.banner-placeholder-container',
    '.ad-banner-wrapper,.bannerAdContainer-DS-EntryPoint1-1,.drrTopAdWrapper',
    '.ad-container,.display-ad-container,.display-ads-container,.DisplayAdsWC,display-ads',
    'cs-native-ad-card,cs-native-ad-card-24,cs-native-ad-card-no-hover',
    'msft-content-card[data-t*="NativeAd"],msft-content-card[id^="contentcard_nativead-"]',
    'msft-article-card:not(.contentCard)', '[id^="nativead"],[id^="nativeAd"]',
    '[data-aop^="stripe.sponsored"],.stripecontainer .adslabel',
    '.me-stripe-tile-content:has(a[href*="?"] .me-stripe-title-subtitle)',
    '[data-t*="RiverPlaceholder"]'
  ] : ['.dfp__container', '.dfp', '.dfp__wrapper', '.dfp__slot', '[class*="dfp"]',
    '[id*="dfp"]', '[class*="publi"]', '[class*="advert"]', '[data-ad-slot]'];
  const combined = selectors.join(',');
  const label = msn ? /^(sponsorowane|sponsored)$/i : /^la suite après cette publicité$/i;
  snapshot = () => {
    const roots = [document];
    let left = 30000, hits = 36, labels = 6;
    for (let r = 0; r < roots.length && left > 0; r++) {
      const walk = document.createTreeWalker(roots[r], NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
      for (let el; --left > 0 && (el = walk.nextNode());) {
        if (el.nodeType === 3) {
          if (!labels || el.length > 64 || !label.test(el.data.trim())) continue;
          labels--;
          let node = el.parentElement;
          for (let i = 0; node && i < 6; i++) {
            const rect = node.getBoundingClientRect();
            const clue = [node.localName, node.id, node.getAttribute('class'), node.getAttribute('data-t')]
              .map(s => s?.slice(0,256)).join(' ');
            record('label', i, mask(selectors.map(s => node.matches(s))),
              mask([node.getRootNode() !== document, node.localName.includes('-'),
                /ad-|[-_]ad|nativead/i.test(clue), /sponsor/i.test(clue), /stripe/i.test(clue),
                /dfp/i.test(clue), /banner/i.test(clue), /slot/i.test(clue),
                paper && !!node.querySelector('.dfp__container')]), Math.round(rect.height));
            node = node.parentElement || node.getRootNode().host;
          }
          continue;
        }
        if (el.shadowRoot && roots.length < 512) roots.push(el.shadowRoot);
        if (!hits || !el.matches(combined)) continue;
        hits--;
        const rect = el.getBoundingClientRect();
        const pseudo = position => paper && /suite après cette publicité/i.test(
          getComputedStyle(el, position).content.slice(0,128));
        record('match', mask(selectors.map(s => el.matches(s))),
          mask([r, pseudo('::before'), pseudo('::after')]),
          Math.round(rect.width), Math.round(rect.height));
      }
    }
    record('layout', Math.round(scrollY), roots.length - 1, +(left <= 0 || roots.length === 512),
      +(hits === 0 || labels === 0));
  };
})();
