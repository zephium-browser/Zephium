// Zephium media grabber: finds the page's downloadable videos and photo posts
// and puts one download icon where the site keeps its own actions: after
// Share on Instagram and YouTube (watch pages and Shorts), right below Comment
// on TikTok. Facebook and plain <video> pages get one floating round icon on
// the media in use. A left click downloads with the Space's default; Shift+
// click or a right click opens the Quality Picker. The page never sees the
// buttons (closed shadow roots), cannot forge a press (trusted events only),
// and reaches only `drain()` under an unguessable key. The host polls
// `drain(show)` for the visible tab; the result is untrusted.
//
// Feeds (TikTok For You, Instagram feed and Reels, YouTube Shorts) recycle
// their items, so nothing here waits for an event on the media itself: a
// mutation observer, scroll and resize, SPA navigation and the host's poll
// all re-anchor the buttons, at most one per action bar.
(function () {
  "use strict";
  const KEY = "__ZEPHIUM_MG_KEY__";
  if (Object.prototype.hasOwnProperty.call(globalThis, KEY)) return;
  if (globalThis.top !== globalThis) return;

  // Captured before any page script runs (document start): a page that
  // later replaces Reflect, Array or Set methods cannot steer these.
  const reflectApply = Reflect.apply;
  const arrayFilter = Array.prototype.filter;
  const arrayIncludes = Array.prototype.includes;
  const defineProperty = Object.defineProperty;
  const stringify = JSON.stringify;
  const getRect = Element.prototype.getBoundingClientRect;
  const qsa = Document.prototype.querySelectorAll;
  const elementQsa = Element.prototype.querySelectorAll;
  const elementQs = Element.prototype.querySelector;
  const closest = Element.prototype.closest;
  const getAttribute = Element.prototype.getAttribute;
  const addListener = EventTarget.prototype.addEventListener;
  const createElement = Document.prototype.createElement;
  const attachShadow = Element.prototype.attachShadow;
  const insertAfter = Element.prototype.after;
  const removeNode = Element.prototype.remove;
  const computedStyle = globalThis.getComputedStyle.bind(globalThis);
  const NativeURL = globalThis.URL;
  const NativeMutationObserver = globalThis.MutationObserver;
  const raf = globalThis.requestAnimationFrame.bind(globalThis);
  const arrayPush = Array.prototype.push;
  const arraySplice = Array.prototype.splice;
  // Tests stand a page address in here; the browser always leaves it null.
  const PAGE_OVERRIDE = /*__ZEPHIUM_MG_PAGE__*/ null;
  const here = () => new NativeURL(PAGE_OVERRIDE || location.href);

  const MIN_W = 240;
  const MIN_H = 140;
  const MIN_IMAGE_H = 200;
  const MAX_MEDIA = 16;
  const MAX_INTENTS = 8;
  const MAX_IMAGES = 30;
  const FEEDBACK_MS = 2500;
  const INSET = 12;

  let show = false;
  let host = null;
  let current = null;
  let hovered = false;
  let pointer = null;
  let playing = null;
  let playingUntil = 0;
  let frame = 0;
  const intents = [];
  // Buttons placed beside a site's own actions, each keyed by the unit it
  // follows, and the display each takes while shown.
  const owned = new Set();
  const ownFor = new WeakMap();
  const displayOf = new WeakMap();

  function apply(fn, self, args) {
    return reflectApply(fn, self, args);
  }

  function attr(el, name) {
    return el ? apply(getAttribute, el, [name]) : null;
  }

  function within(el, selector) {
    return el ? apply(closest, el, [selector]) : null;
  }

  function all(scope, selector) {
    return scope === document
      ? apply(qsa, document, [selector])
      : apply(elementQsa, scope, [selector]);
  }

  function first(scope, selector) {
    return scope ? apply(elementQs, scope, [selector]) : null;
  }

  function text(value, max) {
    if (typeof value !== "string") return null;
    const t = value.replace(/\s+/g, " ").trim();
    return t ? t.slice(0, max) : null;
  }

  function absolute(raw) {
    try {
      const u = new NativeURL(raw, here().href);
      if (u.protocol !== "https:" && u.protocol !== "http:") return null;
      if (u.username || u.password) return null;
      return u.href.length <= 4096 ? u.href : null;
    } catch (_) {
      return null;
    }
  }

  function site() {
    const h = here().hostname.toLowerCase();
    const is = (d) => h === d || h.endsWith("." + d);
    if (is("youtube.com") || h === "youtu.be" || is("youtube-nocookie.com"))
      return "youtube";
    if (is("tiktok.com")) return "tiktok";
    if (is("instagram.com")) return "instagram";
    if (is("facebook.com") || h === "fb.watch") return "facebook";
    return "video";
  }

  function meta(name) {
    const el = document.querySelector(
      `meta[property="${name}"],meta[name="${name}"]`,
    );
    return el ? attr(el, "content") : null;
  }

  // ── Addresses ─────────────────────────────────────────────────────────

  function youtubeUrl(video) {
    const p = here().pathname;
    const shorts = p.match(/^\/shorts\/([\w-]{6,20})/);
    if (shorts) return `https://www.youtube.com/shorts/${shorts[1]}`;
    const v = here().searchParams.get("v");
    if (p === "/watch" && v && /^[\w-]{6,20}$/.test(v))
      return `https://www.youtube.com/watch?v=${v}`;
    const embed = p.match(/^\/embed\/([\w-]{6,20})/);
    if (embed) return `https://www.youtube.com/watch?v=${embed[1]}`;
    // Feed previews and inline players: the nearest video link.
    const card = within(
      video,
      "ytd-rich-item-renderer,ytd-video-renderer,ytd-reel-item-renderer,ytm-shorts-lockup-view-model,a",
    );
    const link =
      card &&
      (card.matches("a")
        ? card
        : first(card, 'a[href*="/watch?v="],a[href*="/shorts/"]'));
    return link ? absolute(attr(link, "href")) : null;
  }

  // The title the watch page or the active Short shows: YouTube's SPA keeps
  // the first page's og:title and often leaves document.title at "YouTube".
  function youtubeTitle() {
    for (const selector of [
      "ytd-watch-metadata h1 yt-formatted-string",
      "h1.ytd-watch-metadata",
      "#above-the-fold #title h1",
      "#title h1 yt-formatted-string",
      "ytd-reel-video-renderer[is-active] h2",
      "ytd-reel-video-renderer[is-active] yt-shorts-video-title-view-model",
      "yt-shorts-video-title-view-model h2",
      "ytm-shorts-video-title-view-model",
      "h1.slim-video-information-title",
    ]) {
      const el = document.querySelector(selector);
      const t = el && text(el.textContent, 300);
      if (t) return t;
    }
    const t = text(document.title, 300);
    const stripped =
      t &&
      t
        .replace(/^\(\d+\+?\)\s*/, "")
        .replace(/\s*-\s*YouTube$/i, "")
        .trim();
    return stripped && stripped.toLowerCase() !== "youtube" ? stripped : null;
  }

  const TIKTOK_CARD =
    "[data-e2e='recommend-list-item-container'],[data-e2e='user-post-item'],[data-e2e='feed-video'],article";
  const TIKTOK_POST = /\/@([\w.-]{1,40})\/(video|photo)\/(\d{6,25})/;

  // A site's own name is no title: TikTok's feed keeps "TikTok - Make Your
  // Day" in og:title and document.title whatever card is in view.
  const GENERIC_TITLE =
    /^(tiktok( - make your day)?|instagram|facebook|watch|reels?|youtube)$/i;

  function pageTitle() {
    const t = text(meta("og:title"), 300) || text(document.title, 300);
    return t && !GENERIC_TITLE.test(t) ? t : null;
  }

  // The card's caption, else its author: never the next card's.
  function tiktokTitle(scope) {
    const desc = first(
      scope,
      "[data-e2e='video-desc'],[data-e2e='browse-video-desc'],[data-e2e='new-desc-span']",
    );
    const caption = desc && text(desc.textContent, 300);
    if (caption) return caption;
    const handle = tiktokHandle(scope);
    return handle ? `@${handle} on TikTok` : null;
  }

  function instagramTitle(scope) {
    const caption = first(scope, "h1");
    const t = caption && text(caption.textContent, 300);
    if (t) return t;
    const author = first(scope, "header a[href^='/'] span,header a[href^='/']");
    const name = author && text(author.textContent, 40);
    return name && /^[\w.]{1,40}$/.test(name) ? `@${name} on Instagram` : null;
  }

  function tiktokHandle(scope) {
    const author = first(
      scope,
      "[data-e2e='video-author-uniqueid'],[data-e2e='browse-username']",
    );
    const name = author && text(author.textContent, 40);
    if (name && /^@?[\w.-]{1,40}$/.test(name)) return name.replace(/^@/, "");
    for (const a of all(scope, 'a[href^="/@"],a[href*="tiktok.com/@"]')) {
      const m = (attr(a, "href") || "").match(/\/@([\w.-]{1,40})(?:[/?#]|$)/);
      if (m) return m[1];
    }
    return null;
  }

  function tiktokId(scope, video) {
    const wrappers = [within(video, '[id^="xgwrapper-"]')];
    for (const el of all(
      scope,
      '[id^="xgwrapper-"],[data-item-id],[data-video-id]',
    ))
      apply(arrayPush, wrappers, [el]);
    for (const el of wrappers) {
      if (!el) continue;
      const raw =
        attr(el, "data-item-id") ||
        attr(el, "data-video-id") ||
        attr(el, "id") ||
        "";
      const m = raw.match(/(\d{15,25})$/);
      if (m) return m[1];
    }
    return null;
  }

  const tiktokPost = (m) => `https://www.tiktok.com/@${m[1]}/${m[2]}/${m[3]}`;

  // The post's own address inside `scope`: a link to it, else the address
  // a viewer prints ("Copy link"), else its item id. A post with no video
  // of its own is a photo post (#fotoslide).
  function tiktokOwnUrl(scope, el) {
    for (const a of all(scope, 'a[href*="/video/"],a[href*="/photo/"]')) {
      const m = (attr(a, "href") || "").match(TIKTOK_POST);
      if (m) return tiktokPost(m);
    }
    for (const node of all(
      scope,
      "[data-e2e='browse-video-link'],[data-e2e$='video-link'],[data-e2e$='copy-link']",
    )) {
      const m = (node.textContent || attr(node, "href") || "").match(
        TIKTOK_POST,
      );
      if (m) return tiktokPost(m);
    }
    const id = tiktokId(scope, el);
    if (!id) return null;
    const kind = first(scope, "video") ? "video" : "photo";
    return `https://www.tiktok.com/@${tiktokHandle(scope) || "_"}/${kind}/${id}`;
  }

  // Strictly inside the card the media sits in: a feed never lends one
  // card's address to the media of the next. A viewer opened over another
  // page (Search, a profile) keeps that page's address, so the post's own
  // comes from inside `scope`, the viewer.
  function tiktokUrl(el, scope) {
    const card = within(el, TIKTOK_CARD);
    if (card) {
      const own = tiktokOwnUrl(card, el);
      if (own) return own;
    }
    const page = here().pathname.match(TIKTOK_POST);
    const feedCard =
      card && card.matches("[data-e2e='recommend-list-item-container']");
    if (page && !feedCard) return tiktokPost(page);
    return scope && scope !== card ? tiktokOwnUrl(scope, el) : null;
  }

  const IG_POST =
    /^(?:https?:\/\/(?:www\.)?instagram\.com)?\/(?:[\w.]+\/)?(reels?|p|tv)\/([\w-]{5,40})/;

  function instagramPermalink(kind, code) {
    return `https://www.instagram.com/${kind === "reels" ? "reel" : kind}/${code}/`;
  }

  // The post a feed item, a reel slide or a post page shows: links inside
  // the enclosing <article> (the timestamp's first), else the page address.
  function instagramUrl(el) {
    const article = within(el, "article");
    if (article) {
      const time = first(article, "a time");
      const own = time && within(time, "a");
      const links = own ? [own] : [];
      for (const a of all(
        article,
        'a[href*="/p/"],a[href*="/reel/"],a[href*="/reels/"],a[href*="/tv/"]',
      ))
        apply(arrayPush, links, [a]);
      for (const a of links) {
        const m = (attr(a, "href") || "").match(IG_POST);
        if (m) return instagramPermalink(m[1], m[2]);
      }
    }
    const m = here().pathname.match(IG_POST);
    return m ? instagramPermalink(m[1], m[2]) : null;
  }

  function facebookUrl(video) {
    const scope =
      within(video, "[role='article'],[data-pagelet^='FeedUnit']") || null;
    for (const a of scope ? all(scope, "a[href]") : []) {
      const href = attr(a, "href") || "";
      if (/\/(reel|videos)\/\d+/.test(href) || /\/watch\/?\?v=\d+/.test(href)) {
        const url = absolute(href);
        if (url) return url;
      }
    }
    const p = here().pathname;
    if (
      /\/(reel|videos)\/\d+/.test(p) ||
      (p.startsWith("/watch") && here().search.includes("v="))
    ) {
      return absolute(here().pathname + here().search);
    }
    return null;
  }

  function pageUrlFor(video) {
    switch (site()) {
      case "youtube":
        return youtubeUrl(video);
      case "tiktok":
        return tiktokUrl(video);
      case "instagram":
        return instagramUrl(video);
      case "facebook":
        return facebookUrl(video);
      default: {
        const src = video.currentSrc || video.src;
        // A plain file can be fetched directly; a stream needs the page.
        const direct = src && !src.startsWith("blob:") ? absolute(src) : null;
        return direct || absolute(here().href);
      }
    }
  }

  // ── Instagram photos ──────────────────────────────────────────────────

  const IG_CDN = /(^|\.)(cdninstagram\.com|fbcdn\.net)$/;

  // The largest candidate of an image's srcset, else what it shows.
  function bestImageUrl(img) {
    let best = img.currentSrc || img.src || "";
    let bestWidth = img.naturalWidth || 0;
    for (const part of (attr(img, "srcset") || "").split(",")) {
      const [src, size] = part.trim().split(/\s+/);
      const width = parseInt(size || "", 10);
      if (src && width > bestWidth) {
        best = src;
        bestWidth = width;
      }
    }
    const url = absolute(best);
    if (!url) return null;
    const u = new NativeURL(url);
    return u.protocol === "https:" && IG_CDN.test(u.hostname) ? url : null;
  }

  const TIKTOK_CDN =
    /(^|\.)(tiktokcdn(-[a-z]+)?\.com|ibyteimg\.com|byteimg\.com|tiktokv\.com)$/;

  function cdnImage(img, cdn) {
    const url =
      cdn === IG_CDN
        ? bestImageUrl(img)
        : absolute(img.currentSrc || img.src || "");
    if (!url) return null;
    const u = new NativeURL(url);
    return u.protocol === "https:" && cdn.test(u.hostname) ? url : null;
  }

  // Every photo of a post, in order: the slides a carousel has loaded, never
  // an avatar (in the header, or named a profile picture) or an icon.
  function postImages(scope, cdn) {
    const out = [];
    const seen = new Set();
    for (const img of all(scope, "img")) {
      if (out.length >= MAX_IMAGES) break;
      if (
        within(img, "header") ||
        /profile picture|avatar/i.test(attr(img, "alt") || "")
      )
        continue;
      const r = apply(getRect, img, []);
      const width = Math.max(r.width, img.naturalWidth || 0);
      if (
        width < MIN_W ||
        Math.max(r.height, img.naturalHeight || 0) < MIN_IMAGE_H
      )
        continue;
      const url = cdnImage(img, cdn);
      if (!url) continue;
      const key = new NativeURL(url).pathname;
      if (seen.has(key)) continue;
      seen.add(key);
      apply(arrayPush, out, [url]);
    }
    return out;
  }

  // A TikTok photo post: a card with photos and no video of its own.
  function tiktokPhoto(card) {
    if (first(card, "video")) return null;
    let best = null;
    let bestArea = 0;
    for (const img of all(card, "img")) {
      const r = apply(getRect, img, []);
      if (r.width < MIN_W || r.height < MIN_IMAGE_H) continue;
      if (within(img, "a[href^='/@']") || !cdnImage(img, TIKTOK_CDN)) continue;
      const area = visibleArea(r);
      if (area > bestArea) {
        best = img;
        bestArea = area;
      }
    }
    return best;
  }

  // A feed post with no video: its main photo (the carousel slide in view),
  // never an avatar or an icon.
  function instagramPhoto(article) {
    let best = null;
    let bestArea = 0;
    for (const img of all(article, "img")) {
      const r = apply(getRect, img, []);
      if (r.width < MIN_W || r.height < MIN_IMAGE_H) continue;
      if ((img.naturalWidth || r.width) < MIN_W) continue;
      if (/profile picture/i.test(attr(img, "alt") || "")) continue;
      const area = visibleArea(r);
      if (area > bestArea && bestImageUrl(img)) {
        best = img;
        bestArea = area;
      }
    }
    return best;
  }

  // ── Candidates ────────────────────────────────────────────────────────

  function visibleArea(r) {
    const w = Math.min(r.right, innerWidth) - Math.max(r.left, 0);
    const h = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0);
    return w > 0 && h > 0 ? w * h : 0;
  }

  function onScreen(r) {
    return !(
      r.bottom <= 0 ||
      r.right <= 0 ||
      r.top >= innerHeight ||
      r.left >= innerWidth
    );
  }

  function visibleVideos() {
    const out = [];
    for (const v of all(document, "video")) {
      const r = apply(getRect, v, []);
      if (r.width < MIN_W || r.height < MIN_H || !onScreen(r)) continue;
      apply(arrayPush, out, [v]);
      if (out.length >= MAX_MEDIA) break;
    }
    return out;
  }

  // Every media element of the page: big visible videos, and on Instagram
  // the photo of each feed post that has no video.
  function candidates() {
    const out = visibleVideos();
    if (site() === "tiktok") {
      for (const card of all(document, TIKTOK_CARD)) {
        if (out.length >= MAX_MEDIA) break;
        if (!onScreen(apply(getRect, card, []))) continue;
        const img = tiktokPhoto(card);
        if (img) apply(arrayPush, out, [img]);
      }
    }
    if (site() === "instagram") {
      for (const article of all(document, "article")) {
        if (out.length >= MAX_MEDIA) break;
        if (first(article, "video")) continue;
        const r = apply(getRect, article, []);
        if (!onScreen(r)) continue;
        const img = instagramPhoto(article);
        if (img) apply(arrayPush, out, [img]);
      }
    }
    return out;
  }

  function describe(el) {
    if (!el || !el.isConnected) return null;
    const s = site();
    if (el instanceof HTMLImageElement && s === "tiktok") {
      const card = within(el, TIKTOK_CARD) || document.body;
      const url = tiktokUrl(el);
      const images = postImages(card, TIKTOK_CDN);
      if (!url || !images.length) return null;
      return {
        url,
        site: s,
        title: tiktokTitle(card) || pageTitle(),
        thumbnail: images[0],
        images,
      };
    }
    if (el instanceof HTMLImageElement) {
      const url = instagramUrl(el);
      const image = bestImageUrl(el);
      if (!url || !image) return null;
      const article = within(el, "article");
      const images = article ? postImages(article, IG_CDN) : [image];
      return {
        url,
        site: s,
        title:
          (article && instagramTitle(article)) || text(attr(el, "alt"), 300),
        thumbnail: image,
        images: images.length ? images : [image],
      };
    }
    const url = pageUrlFor(el);
    if (!url) return null;
    let title = null;
    let images = [];
    if (s === "youtube") title = youtubeTitle();
    else if (s === "tiktok")
      title = tiktokTitle(within(el, TIKTOK_CARD) || document.body);
    else if (s === "instagram") {
      const article = within(el, "article");
      if (article) {
        title = instagramTitle(article);
        // A carousel mixing videos and photos: the photos it has loaded.
        images = postImages(article, IG_CDN);
      }
    }
    return {
      url,
      site: s,
      title: title || pageTitle(),
      thumbnail: absolute(
        attr(el, "poster") || (s === "youtube" ? "" : meta("og:image")) || "",
      ),
      images,
    };
  }

  // A feed (known site) keeps the button on the media in view even when the
  // pointer is elsewhere; other pages show it on hover or while one plays.
  function feedSite() {
    return site() !== "video";
  }

  function under(x, y, list) {
    for (const el of list) {
      const r = apply(getRect, el, []);
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return el;
    }
    return null;
  }

  // The media in use: under the pointer, else the one playing, else on a
  // feed the one that fills most of the viewport (at least 35% of itself).
  function pickActive() {
    const list = apply(arrayFilter, candidates(), [(el) => describe(el)]);
    const now = Date.now();
    if (pointer) {
      const el = under(pointer.x, pointer.y, list);
      if (el) return el;
    }
    if (playing && now < playingUntil && apply(arrayIncludes, list, [playing]))
      return playing;
    if (!feedSite()) return null;
    let best = null;
    let bestArea = 0;
    for (const el of list) {
      const r = apply(getRect, el, []);
      const area = visibleArea(r);
      if (area >= r.width * r.height * 0.35 && area > bestArea) {
        best = el;
        bestArea = area;
      }
    }
    return best;
  }

  // ── Buttons ───────────────────────────────────────────────────────────
  // Styled through the CSSOM only: a page's strict style-src blocks <style>
  // elements, even in a shadow root, but never element.style. Every button
  // is one icon: a left click downloads with the Space's default; Shift+click
  // or a right click opens the Quality Picker.

  const REDUCED = globalThis.matchMedia
    ? globalThis.matchMedia("(prefers-reduced-motion: reduce)")
    : null;

  function css(el, styles) {
    for (const name in styles)
      el.style.setProperty(name, styles[name], "important");
  }

  const DOWNLOAD_ICON = "M12 4v11m0 0 4.5-4.5M12 15l-4.5-4.5M5 19.5h14";
  const DONE_ICON = "m5.5 12.5 4.2 4.2L18.5 8";
  const BUSY_ICON = "M6 12h.01M12 12h.01M18 12h.01";
  const QUICK_TITLE = "Download (Shift+click or right-click for quality)";
  const PICKER_TITLE = "Choose video or audio quality";
  const FOCUS_RING = "0 0 0 2px #8ab4ff";

  function icon(path, size) {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    css(svg, { width: `${size}px`, height: `${size}px`, flex: "none" });
    const p = document.createElementNS(ns, "path");
    p.setAttribute("d", path);
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", "currentColor");
    p.setAttribute("stroke-width", "2");
    p.setAttribute("stroke-linecap", "round");
    p.setAttribute("stroke-linejoin", "round");
    svg.append(p);
    return svg;
  }

  function setIcon(svg, path) {
    const p = svg.firstChild;
    if (p) p.setAttribute("d", path);
  }

  // A page colour worth borrowing: anything but fully transparent.
  function painted(value) {
    return value &&
      value !== "transparent" &&
      !/^rgba\([^)]*,\s*0\)$/.test(value)
      ? value
      : null;
  }

  // One download button in a closed shadow root. `look` is the site's own
  // shape: size, radius, colours, and how the host element sits in its row.
  // `media()` names what a press saves, read at the moment of the press.
  function downloadButton(look, media) {
    const own = apply(createElement, document, [look.tag]);
    displayOf.set(own, look.display);
    css(own, {
      all: "initial",
      display: show ? look.display : "none",
      "align-items": "center",
      "justify-content": "center",
      "vertical-align": "middle",
      "box-sizing": "border-box",
      color: look.color || "currentColor",
    });
    if (look.host) css(own, look.host);
    const root = apply(attachShadow, own, [{ mode: "closed" }]);
    const defaultKind = look.clickKind === "picker" ? "picker" : "quick";
    const restTitle =
      look.title || (defaultKind === "picker" ? PICKER_TITLE : QUICK_TITLE);
    const b = apply(createElement, document, ["button"]);
    b.type = "button";
    b.title = restTitle;
    b.setAttribute(
      "aria-label",
      look.ariaLabel || (defaultKind === "picker" ? PICKER_TITLE : "Download"),
    );
    const rest = look.background || "transparent";
    css(b, {
      all: "unset",
      display: "inline-flex",
      "align-items": "center",
      "justify-content": "center",
      width: `${look.size}px`,
      height: `${look.size}px`,
      "border-radius": look.radius || "50%",
      background: rest,
      border: look.border || "none",
      "box-shadow": look.shadow || "none",
      "backdrop-filter": look.blur || "none",
      "-webkit-backdrop-filter": look.blur || "none",
      cursor: "pointer",
      color: "inherit",
      "box-sizing": "border-box",
      transition: REDUCED && REDUCED.matches ? "none" : "background 120ms ease",
    });
    const svg = icon(DOWNLOAD_ICON, look.icon);
    b.append(svg);
    apply(addListener, b, [
      "pointerenter",
      () => css(b, { background: look.hover }),
    ]);
    apply(addListener, b, ["pointerleave", () => css(b, { background: rest })]);
    apply(addListener, b, [
      "focus",
      () => css(b, { "box-shadow": FOCUS_RING }),
    ]);
    apply(addListener, b, [
      "blur",
      () => css(b, { "box-shadow": look.shadow || "none" }),
    ]);
    let busy = 0;
    let done = 0;
    const fire = (kind) => {
      const found = media();
      if (!found || intents.length >= MAX_INTENTS) return;
      apply(arrayPush, intents, [{ kind, media: found }]);
      clearTimeout(busy);
      clearTimeout(done);
      if (kind === "picker") {
        setIcon(svg, DOWNLOAD_ICON);
        b.title = restTitle;
        return;
      }
      setIcon(svg, BUSY_ICON);
      b.title = "Starting\u2026";
      busy = setTimeout(() => {
        setIcon(svg, DONE_ICON);
        b.title = "Downloading";
      }, 450);
      done = setTimeout(() => {
        setIcon(svg, DOWNLOAD_ICON);
        b.title = restTitle;
      }, FEEDBACK_MS);
    };
    apply(addListener, b, [
      "click",
      (event) => {
        event.stopPropagation();
        event.preventDefault();
        if (!event.isTrusted) return;
        fire(event.shiftKey ? "picker" : defaultKind);
      },
    ]);
    apply(addListener, b, [
      "contextmenu",
      (event) => {
        event.stopPropagation();
        event.preventDefault();
        if (!event.isTrusted) return;
        fire("picker");
      },
    ]);
    for (const type of [
      "pointerdown",
      "mousedown",
      "mouseup",
      "dblclick",
      "touchstart",
    ]) {
      apply(addListener, b, [type, (e) => e.stopPropagation()]);
    }
    root.append(b);
    return own;
  }

  // ── Anchored buttons: beside the site's own actions ───────────────────

  // The whole unit a control sits in within its action row: it climbs while
  // the parent holds nothing else of the row, so the unit keeps the
  // control's own count ("✈ 388") and the button goes after both. `null`
  // when no row is found within a few levels.
  function actionUnit(control, isAction) {
    let unit = control;
    for (let i = 0; i < 8 && unit.parentElement; i += 1) {
      const parent = unit.parentElement;
      for (const child of parent.children) {
        if (child !== unit && !owned.has(child) && isAction(child)) return unit;
      }
      unit = parent;
    }
    return null;
  }

  // Puts `make()`'s button right after `unit`, once: a known button that
  // still sits there is kept, one the page moved or dropped is replaced.
  function anchor(unit, make) {
    const known = ownFor.get(unit);
    if (known && known.isConnected && known.previousElementSibling === unit)
      return known;
    if (known) apply(removeNode, known, []);
    const next = unit.nextElementSibling;
    if (next && owned.has(next)) apply(removeNode, next, []);
    const own = make();
    apply(insertAfter, unit, [own]);
    ownFor.set(unit, own);
    owned.add(own);
    return own;
  }

  // Instagram: after the Share control and its count, one per post.
  const SHARE_LABEL =
    /^(share|share post|bagikan|bagikan postingan|kirim|send)$/i;

  function shareControls() {
    const out = [];
    for (const svg of all(document, "svg[aria-label]")) {
      if (out.length >= MAX_MEDIA) break;
      if (!SHARE_LABEL.test((attr(svg, "aria-label") || "").trim())) continue;
      const control = within(svg, "[role='button'],button,a");
      if (control && onScreen(apply(getRect, control, [])))
        apply(arrayPush, out, [control]);
    }
    return out;
  }

  // The post a Share control belongs to: its <article>, else (Reels, a post
  // page) the nearest ancestor that holds a video or a photo.
  function postScope(control) {
    const article = within(control, "article");
    if (article) return article;
    let node = control.parentElement;
    for (let i = 0; node && i < 14; i += 1, node = node.parentElement) {
      if (first(node, "video") || instagramPhoto(node)) return node;
    }
    return null;
  }

  // The whole post: its address, caption and every photo it has loaded.
  function describePost(scope) {
    const media = first(scope, "video") || instagramPhoto(scope);
    const found = media ? describe(media) : null;
    const url =
      (found && found.url) || instagramUrl(first(scope, "a,div") || scope);
    if (!url) return null;
    const images = postImages(scope, IG_CDN);
    return {
      url,
      site: "instagram",
      title: instagramTitle(scope) || (found && found.title) || pageTitle(),
      thumbnail: (found && found.thumbnail) || images[0] || null,
      images: images.length ? images : (found && found.images) || [],
    };
  }

  const hasIcon = (child) =>
    child.matches("svg[aria-label]") || !!first(child, "svg[aria-label]");

  function syncInstagram() {
    for (const control of shareControls()) {
      const scope = postScope(control);
      if (!scope) continue;
      let unit = actionUnit(control, hasIcon);
      if (!unit) {
        // No row: after the control's own wrappers and its count.
        unit = control;
        while (unit.parentElement && unit.parentElement.childElementCount === 1)
          unit = unit.parentElement;
      }
      anchor(unit, () =>
        downloadButton(
          {
            tag: "zephium-post-download",
            display: "inline-flex",
            size: 40,
            icon: 24,
            color: computedStyle(control).color,
            hover: "rgba(127, 127, 127, 0.16)",
          },
          () => (scope.isConnected ? describePost(scope) : null),
        ),
      );
    }
  }

  // YouTube: beside Share on a watch page and in each Short's action bar.
  const YT_ACTIONS =
    "#top-level-buttons-computed,ytd-watch-metadata #actions,#actions.ytd-reel-player-overlay-renderer,reel-action-bar-view-model,ytd-reel-video-renderer #actions,ytd-shorts #actions";

  function youtubeShareButtons() {
    const out = [];
    for (const b of all(document, "button[aria-label],#share-button button")) {
      if (out.length >= MAX_MEDIA) break;
      const label = (attr(b, "aria-label") || "").trim();
      const share = within(b, "#share-button") || SHARE_LABEL.test(label);
      if (!share || !within(b, YT_ACTIONS)) continue;
      if (!onScreen(apply(getRect, b, []))) continue;
      apply(arrayPush, out, [b]);
    }
    return out;
  }

  function youtubeId(url) {
    const m = (url || "").match(/(?:[?&]v=|\/shorts\/)([\w-]{6,20})/);
    return m ? m[1] : null;
  }

  function describeYoutube() {
    const url = youtubeUrl(null);
    if (!url) return null;
    const id = youtubeId(url);
    return {
      url,
      site: "youtube",
      title: youtubeTitle() || pageTitle(),
      thumbnail: id ? `https://i.ytimg.com/vi/${id}/hqdefault.jpg` : null,
      images: [],
    };
  }

  const hasButton = (child) =>
    child.matches("button,[role='button']") ||
    !!first(child, "button,[role='button']");

  function syncYoutube() {
    for (const share of youtubeShareButtons()) {
      const unit = actionUnit(share, hasButton);
      if (!unit) continue;
      const shorts = !!within(
        share,
        "reel-action-bar-view-model,ytd-reel-video-renderer,ytd-reel-player-overlay-renderer,ytd-shorts",
      );
      const style = computedStyle(share);
      const background =
        painted(style.backgroundColor) || "rgba(127, 127, 127, 0.14)";
      anchor(unit, () =>
        downloadButton(
          shorts
            ? {
                tag: "zephium-post-download",
                display: "flex",
                host: { margin: "0 0 16px", "justify-content": "center" },
                size: 48,
                icon: 24,
                color: style.color,
                background,
                hover: "rgba(127, 127, 127, 0.3)",
                clickKind: "picker",
              }
            : {
                tag: "zephium-post-download",
                display: "inline-flex",
                host: { "margin-left": "8px", "flex-shrink": "0" },
                size: 36,
                icon: 20,
                color: style.color,
                background,
                hover: "rgba(127, 127, 127, 0.3)",
                clickKind: "picker",
              },
          describeYoutube,
        ),
      );
    }
  }

  // TikTok: right below Comment in the post's action bar, in every view
  // (For You, Following, a profile or Search modal, /video/ and /photo/).
  const TIKTOK_COMMENT =
    "[data-e2e='comment-icon'],[data-e2e='browse-comment-icon'],[data-e2e$='comment-icon']";

  // The post an action bar belongs to: its feed card, else the nearest
  // ancestor holding the post's video or photos.
  function tiktokScope(control) {
    const card = within(control, TIKTOK_CARD);
    if (card) return card;
    let node = control.parentElement;
    for (let i = 0; node && i < 16; i += 1, node = node.parentElement) {
      if (first(node, "video") || tiktokPhoto(node)) return node;
    }
    return null;
  }

  function describeTiktok(scope) {
    const video = first(scope, "video");
    const url = tiktokUrl(video || scope, scope);
    if (!url) return null;
    // A video's cover is no photo: only a slideshow names its photos.
    const images = video ? [] : postImages(scope, TIKTOK_CDN);
    return {
      url,
      site: "tiktok",
      title: tiktokTitle(scope) || pageTitle(),
      thumbnail: images[0] || absolute(attr(video, "poster") || "") || null,
      images,
    };
  }

  const hasTiktokAction = (child) =>
    hasButton(child) || !!first(child, "[data-e2e$='-icon']");

  function syncTiktok() {
    let n = 0;
    for (const control of all(document, TIKTOK_COMMENT)) {
      if (n >= MAX_MEDIA) break;
      if (!onScreen(apply(getRect, control, []))) continue;
      const scope = tiktokScope(control);
      const unit = scope && actionUnit(control, hasTiktokAction);
      if (!unit) continue;
      n += 1;
      const circle = apply(getRect, control, []);
      const size = Math.round(Math.min(56, Math.max(32, circle.width || 48)));
      const style = computedStyle(control);
      anchor(unit, () =>
        downloadButton(
          {
            tag: "zephium-post-download",
            display: "flex",
            host: { margin: "8px 0", "justify-content": "center" },
            size,
            icon: Math.round(size / 2),
            color: style.color,
            background:
              painted(style.backgroundColor) || "rgba(127, 127, 127, 0.16)",
            hover: "rgba(127, 127, 127, 0.3)",
          },
          () => (scope.isConnected ? describeTiktok(scope) : null),
        ),
      );
    }
  }

  function syncAnchored() {
    for (const own of owned) {
      if (!own.isConnected) owned.delete(own);
      else css(own, { display: show ? displayOf.get(own) : "none" });
    }
    if (!show) return;
    const s = site();
    if (s === "instagram") syncInstagram();
    else if (s === "youtube") syncYoutube();
    else if (s === "tiktok") syncTiktok();
  }

  // ── The floating button: Facebook and plain <video> pages ─────────────
  // Sites with an action bar get their button there and never this one.

  function floats() {
    const s = site();
    return s === "facebook" || s === "video";
  }

  function ensureFloat() {
    if (host) return;
    host = downloadButton(
      {
        tag: "zephium-media-grabber",
        display: "block",
        size: 36,
        icon: 18,
        color: "#fff",
        background: "rgba(18, 18, 22, 0.72)",
        border: "1px solid rgba(255, 255, 255, 0.22)",
        shadow: "0 4px 16px rgba(0, 0, 0, 0.32)",
        blur: "blur(12px) saturate(1.4)",
        hover: "rgba(18, 18, 22, 0.9)",
      },
      () => (current ? describe(current) : null),
    );
    css(host, {
      position: "fixed",
      "z-index": "2147483646",
      top: "0",
      left: "0",
      opacity: "0",
      "pointer-events": "none",
      transition: REDUCED && REDUCED.matches ? "none" : "opacity 140ms ease",
    });
    apply(addListener, host, [
      "pointerenter",
      () => {
        hovered = true;
      },
    ]);
    apply(addListener, host, [
      "pointerleave",
      () => {
        hovered = false;
        schedule();
      },
    ]);
    (document.fullscreenElement || document.documentElement).append(host);
  }

  // Portrait players keep their own actions on the right edge: the button
  // sits top-left there, top-right elsewhere, inset from the media's corner.
  function vertical(rect) {
    return (
      site() === "facebook" &&
      (rect.height > rect.width * 1.15 || /\/reels?\//.test(here().pathname))
    );
  }

  function place(el) {
    ensureFloat();
    const parent = document.fullscreenElement || document.documentElement;
    if (host.parentNode !== parent) parent.append(host);
    const r = apply(getRect, el, []);
    const width = host.offsetWidth || 36;
    const left = vertical(r) ? r.left + INSET : r.right - width - INSET;
    const top = Math.max(r.top, 0) + INSET;
    host.style.setProperty(
      "transform",
      `translate(${Math.max(4, Math.round(left))}px, ${Math.max(4, Math.round(top))}px)`,
      "important",
    );
    css(host, { opacity: "1", display: "block", "pointer-events": "auto" });
    host.setAttribute("data-on", "");
  }

  function hide() {
    if (host) {
      host.removeAttribute("data-on");
      css(host, { opacity: "0", "pointer-events": "none" });
    }
    current = null;
  }

  function update() {
    frame = 0;
    syncAnchored();
    if (!show || !floats()) {
      hide();
      return;
    }
    // The button stays put while the pointer is on it.
    if (hovered && current && current.isConnected) {
      place(current);
      return;
    }
    const next = pickActive();
    if (!next) {
      hide();
      return;
    }
    current = next;
    place(next);
  }

  function schedule() {
    if (!frame) frame = raf(update);
  }

  apply(addListener, document, [
    "pointermove",
    (event) => {
      if (!event.isTrusted) return;
      pointer = { x: event.clientX, y: event.clientY };
      if (show) schedule();
    },
    { passive: true, capture: true },
  ]);
  apply(addListener, document, [
    "mouseout",
    (event) => {
      // Left the window: nothing is under the pointer any more.
      if (!event.relatedTarget) {
        pointer = null;
        if (show) schedule();
      }
    },
    { passive: true, capture: true },
  ]);
  apply(addListener, document, [
    "play",
    (event) => {
      const v = event.target;
      if (!(v instanceof HTMLVideoElement)) return;
      playing = v;
      playingUntil = Date.now() + 4000;
      if (show) schedule();
    },
    true,
  ]);
  for (const type of [
    "scroll",
    "resize",
    "fullscreenchange",
    "yt-navigate-finish",
    "popstate",
    "load",
  ]) {
    apply(
      addListener,
      type === "scroll" || type === "resize" || type === "load"
        ? globalThis
        : document,
      [
        type,
        () => {
          if (show) schedule();
        },
        { passive: true, capture: true },
      ],
    );
  }
  // Feeds swap their items in place; any change to the tree re-picks (once
  // per frame, whatever the page churns).
  if (NativeMutationObserver) {
    const observer = new NativeMutationObserver(() => {
      if (show) schedule();
    });
    const watch = () =>
      observer.observe(document.documentElement, {
        childList: true,
        subtree: true,
      });
    if (document.documentElement) watch();
    else
      apply(addListener, document, ["DOMContentLoaded", watch, { once: true }]);
  }

  function drain(enabled) {
    show = enabled === true;
    if (show) update();
    else {
      hide();
      syncAnchored();
    }
    const media = [];
    const seen = new Set();
    for (const el of candidates()) {
      const m = describe(el);
      if (m && !seen.has(m.url)) {
        seen.add(m.url);
        apply(arrayPush, media, [m]);
      }
    }
    const batch = apply(arraySplice, intents, [0, intents.length]);
    // Built from primitive strings only: JSON.stringify of a string never
    // consults toJSON, so the page cannot rewrite the result.
    const str = (v) => (typeof v === "string" ? stringify(v) : "null");
    // A press names the post's photos; the media list needs none.
    const list = (items) => {
      let out = "[";
      const n = Math.min(items ? items.length : 0, MAX_IMAGES);
      for (let i = 0; i < n; i += 1) out += (i ? "," : "") + str(items[i]);
      return out + "]";
    };
    const one = (m, withImages) =>
      `{"url":${str(m.url)},"site":${str(m.site)},"title":${str(m.title)},"thumbnail":${str(m.thumbnail)}` +
      (withImages ? `,"images":${list(m.images)}` : "") +
      "}";
    let out = '{"media":[';
    for (let i = 0; i < media.length; i += 1)
      out += (i ? "," : "") + one(media[i], false);
    out += '],"intents":[';
    for (let i = 0; i < batch.length; i += 1) {
      const kind = batch[i].kind === "picker" ? "picker" : "quick";
      out += `${i ? "," : ""}{"kind":"${kind}","media":${one(batch[i].media, true)}}`;
    }
    return out + "]}";
  }

  defineProperty(globalThis, KEY, {
    value: Object.freeze({ drain }),
    writable: false,
    configurable: false,
    enumerable: false,
  });
})();
