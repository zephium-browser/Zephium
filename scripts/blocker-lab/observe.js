// Fixed main-document probe. All results are untrusted, numeric observations.
(() => {
  if (window !== top || location.protocol !== 'https:') return;
  const start = performance.now.bind(performance);
  const event = window.addEventListener.bind(window);
  const count = {errors: 0, rejected: 0, consoleErrors: 0, resourceErrors: 0, overflow: 0};
  event('error', e => { count[e.target === window ? 'errors' : 'resourceErrors']++; }, true);
  event('unhandledrejection', () => count.rejected++);
  const error = console.error.bind(console);
  console.error = (...args) => { count.consoleErrors++; return error(...args); };
  performance.setResourceTimingBufferSize(4096);
  event('resourcetimingbufferfull', () => count.overflow++);

  const watch = location.hostname === 'www.youtube.com' && location.pathname === '/watch';
  const video = {pre: 0, mid: 0, motion: null, content: null, seek: 0, resumed: 0, seconds: 0};
  let ad = false, counted = false, previous = null, seekTo = null, framePending = false;
  function sample() {
    const player = document.querySelector('#movie_player');
    const v = player?.querySelector('video');
    if (!v) return;
    const showing = player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting');
    if (!showing) counted = false;
    ad = showing;
    v.muted = true;
    if (v.paused && !v.ended && !document.querySelector('ytd-consent-bump-v2-lightbox'))
      v.play().catch(() => {});
    if (previous !== v) { previous = v; framePending = false; }
    if (v.requestVideoFrameCallback && !framePending) {
      framePending = true;
      v.requestVideoFrameCallback((now, frame) => {
        if (previous !== v) return;
        framePending = false;
        if (frame.mediaTime <= 0 || v.paused || v.seeking) return;
        video.motion ??= Math.round(now);
        if (ad || player.classList.contains('ad-showing')) {
          if (!counted) video[video.content === null ? 'pre' : 'mid']++;
          counted = true;
        } else {
          video.content ??= Math.round(now);
          if (seekTo !== null && frame.mediaTime > seekTo) video.resumed = 1;
        }
      });
    }
    if (!showing && !v.seeking && video.content !== null) {
      video.seconds = Math.floor(v.currentTime);
      if (v.duration > 480 && v.currentTime >= 6 && v.currentTime < 30 && !video.seek) {
        video.seek = 1;
        seekTo = Math.floor(v.duration / 2);
        v.currentTime = seekTo;
      }
    }
  }
  if (watch) {
    const tick = setInterval(sample, 200);
    setTimeout(() => clearInterval(tick), 45000);
    event('pagehide', () => clearInterval(tick), {once:true});
  }
  // Restrict rejection to the first-party consent form. Never guess by position.
  if (['consent.google.com','consent.youtube.com'].includes(location.host)) {
    event('DOMContentLoaded', () => {
      for (const b of document.querySelectorAll('form button')) {
        if (!b.form || b.disabled) continue;
        const action = new URL(b.hasAttribute('formaction') ? b.formAction : b.form.action);
        if (action.origin === location.origin && action.pathname === '/save' &&
            /^(Reject all|Odrzuć wszystko|Alle ablehnen|Tout refuser)$/i.test(b.textContent.trim())) {
          b.click(); break;
        }
      }
    }, {once:true});
  }

  const hosts = /(^|\.)(doubleclick\.net|googlesyndication\.com|googleadservices\.com|amazon-adsystem\.com|adnxs\.com|criteo\.com|pubmatic\.com|rubiconproject\.com|taboola\.com|outbrain\.com|adsrvr\.org|openx\.net|casalemedia\.com|adsafeprotected\.com)$/;
  // Cross-origin timing is usually opaque. Count a matching native load
  // event as evidence for one entry, never count a failed request as an ad.
  const loaded = new Map();
  event('load', e => {
    if (!e.isTrusted || loaded.size >= 512) return;
    const t = e.target;
    if (!(t instanceof HTMLImageElement || t instanceof HTMLScriptElement)) return;
    const src = t.currentSrc || t.src;
    if (!src || src.length > 2048 || !src.startsWith('https://')) return;
    if (hosts.test(new URL(src).hostname)) loaded.set(src, (loaded.get(src) || 0) + 1);
  }, true);
  const paint = name => Math.round(performance.getEntriesByName(name,'paint')[0]?.startTime || 0) || null;
  let idle = null;
  Object.defineProperty(window, '__measurePage', { value: (final) => {
    const nav = performance.getEntriesByType('navigation')[0];
    const resources = performance.getEntriesByType('resource').slice(0,4096);
    let last = nav?.loadEventEnd || 0, bytes = nav?.transferSize || 0, ads = 0, opaque = 0, unknownAds = 0;
    const evidence = final && new Map(loaded);
    for (const r of resources) {
      last = Math.max(last, r.responseEnd);
      if (!final) continue;
      bytes += r.transferSize || 0;
      if (!r.transferSize) opaque++;
      if (r.name.length > 32768 || !r.name.startsWith('https://')) continue;
      if (hosts.test(new URL(r.name).hostname)) {
        if (r.responseStatus >= 400) continue;
        const count = evidence.get(r.name) || 0;
        if (count) evidence.set(r.name, count - 1);
        if (count || r.transferSize || r.encodedBodySize || r.responseStatus >= 200) ads++;
        else unknownAds++;
      }
    }
    if (nav?.loadEventEnd && start() - last >= 500) idle ??= Math.round(last + 500);
    if (!final) return {idle, ready: document.readyState === 'complete' ? 1 : 0};
    const root = document.documentElement;
    const visible = e => {
      const r = e.getBoundingClientRect();
      return r.width >= 30 && r.height >= 20 && r.bottom > 0 && r.top < innerHeight &&
        r.right > 0 && r.left < innerWidth && getComputedStyle(e).visibility === 'visible';
    };
    const slots = document.querySelectorAll('[id^="div-gpt-ad"],iframe[id^="google_ads"],ins.adsbygoogle,.ad-slot,.ad-container,.ad-wrapper,[data-ad-slot],shreddit-ad-post,ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,.mntl-leaderboard-spacer,.mm-ads-gpt-adunit,fbs-ad');
    let boxes = 0, empty = 0;
    for (let i = 0; i < Math.min(256, slots.length); i++) {
      const e = slots[i];
      if (!visible(e)) continue;
      boxes++;
      if (!e.matches('iframe') && !e.querySelector('iframe,img,video,canvas,svg') && !e.innerText?.trim()) empty++;
    }
    return {...count, ...video, idle, paint:paint('first-paint'), fcp:paint('first-contentful-paint'),
      load:Math.round(nav?.loadEventEnd || 0) || null, status:nav?.responseStatus || null,
      bytes, ads, unknownAds, opaque, resources:resources.length, boxes, empty, hidden:+document.hidden,
      scrollWidth:Math.max(0,root.scrollWidth-innerWidth), height:root.scrollHeight,
      frames:document.querySelectorAll('iframe').length, images:document.images.length,
      dialogs:document.querySelectorAll('[role=dialog],dialog[open]').length,
      wall:+!!document.querySelector('ytd-enforcement-message-view-model,yt-playability-error-supported-renderers'),
      watch:+watch, consentHost:+location.hostname.startsWith('consent.')};
  }});
})();
