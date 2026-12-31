const doc = document;
const get = (proto, name) => Object.getOwnPropertyDescriptor(proto, name).get;
const ready = get(Document.prototype, "readyState");
const one = Element.prototype.querySelector;
const all = Document.prototype.querySelectorAll;
const findOne = Document.prototype.querySelector;
const many = Element.prototype.querySelectorAll;
const Cache = WeakMap, lookup = WeakMap.prototype.get, remember = WeakMap.prototype.set;
const matches = Element.prototype.matches;
const nearest = Element.prototype.closest;
const attr = Element.prototype.getAttribute;
const currentSrc = get(HTMLImageElement.prototype, "currentSrc");
const item = NodeList.prototype.item;
const complete = get(HTMLImageElement.prototype, "complete");
const loading = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "loading");
const naturalWidth = get(HTMLImageElement.prototype, "naturalWidth");
const bounds = Element.prototype.getBoundingClientRect;
const ceil = Math.ceil, floor = Math.floor;
const first = get(Node.prototype, "firstChild");
const next = get(Node.prototype, "nextSibling");
const parent = get(Node.prototype, "parentNode");
const kind = get(Node.prototype, "nodeType");
const tag = get(Element.prototype, "localName");
const substring = CharacterData.prototype.substringData;
const cut = String.prototype.slice;
const test = RegExp.prototype.exec;
const decode = decodeURIComponent;
const parseJson = JSON.parse;
const owns = Object.prototype.hasOwnProperty;
const select = (el, selector) => el && apply(one, el, [selector]);
const attribute = (el, key) => (el && apply(attr, el, [key])) || "";
const within = (el, selector) => apply(nearest, el, [selector]);
const hiddenText = 'script,style,svg,template,noscript,[hidden],[inert],[aria-hidden="true"],[style*="display:none" i],[style*="display: none" i],[style*="visibility:hidden" i],[style*="visibility: hidden" i]';
// Not on the page at all. What is only hidden from a voice still is.
const unseen = 'script,style,svg,template,noscript,[hidden],[style*="display:none" i],[style*="display: none" i]';
const excluded = hiddenText +
  ',a[rel~="sponsored"],.result--ad,#tads,#tadsb,.uEierd,[data-text-ad],.commercial-unit-desktop-top,.related-question-pair,[data-initq],#bres,g-accordion-expander,[aria-label="People also ask"],[aria-label="AI Overview"],[data-attrid="wa:/description"],[jsname="N760b"],.b_ad,[data-layout="ad"],[data-type="ad"],[data-testid="ad"],[aria-label="Sponsored"],[aria-label="Sponsorisé"],[aria-label="Sponsorisé par"],[aria-label="Annonces"],[aria-label="Ads"]';
const escape = (value) => {
  let out = "";
  for (let i = 0; i < value.length; i++) {
    const c = value[i];
    out +=
      c === "&"
        ? "&amp;"
        : c === '"'
          ? "&quot;"
          : c === "<"
            ? "&lt;"
            : c === ">"
              ? "&gt;"
              : c;
  }
  return out;
};
function words(root, limit, video, omit, checked = false) {
  let out = "",
    node = root;
  for (let steps = 0; node && steps < 256 && out.length < limit; steps++) {
    const type = apply(kind, node, []);
    if (type === 3) {
      const gap = video && out ? " " : "";
      let text = apply(substring, node, [0, limit - out.length - gap.length]);
      // Read the clock before joining adjacent spans. A title can start
      // with another digit, or even a time of its own.
      if (video) {
        const clock = apply(test, /^\s*(\d{1,3}:(?:[0-5]\d:)?[0-5]\d)\s*$/, [text]);
        const age = apply(test, /^\s*(\d{1,3} (?:seconds?|minutes?|hours?|days?|weeks?|months?|years?) ago)\s*$/i, [text]);
        if (clock && !video.duration && !apply(test, /\S/, [out])) {
          video.duration = clock[1];
          text = "";
        } else if (age) {
          video.age = age[1];
          text = "";
        }
      }
      if (text) out += gap + text;
    }
    if (
      type === 1 && (!video || (node !== video.channel && node !== video.date)) &&
      !(node === root ? !checked && within(node, omit || hiddenText) : apply(matches, node, [omit || hiddenText]))
    ) {
      const child = apply(first, node, []);
      if (child) {
        node = child;
        continue;
      }
    }
    while (node !== root && !apply(next, node, []))
      node = apply(parent, node, []);
    node = node === root ? null : apply(next, node, []);
  }
  return omit && node ? "" : out;
}
// What stands in a box, one line for each part the page sets apart: a block
// of its own, or a name between dots. `without` is left out with all it holds.
const separate = /^\s*[·•‧⋅|]\s*$/, block = /^(?:div|p|li|h[1-6]|tr|td|section|article)$/;
function parts(root, limit, without, omit = hiddenText) {
  let out = "", node = root, apart = false;
  const add = (text) => {
    if (apply(test, separate, [text])) return void (apart = true);
    if (!apply(test, /\S/, [text])) return void (out && !apart && (out += " "));
    if (apart && out) out += "\n";
    apart = false;
    for (let i = 0; i < text.length; i++) out += text[i] === "\n" ? " " : text[i];
  };
  for (let steps = 0; node && steps < 512 && out.length < limit; steps++) {
    const type = apply(kind, node, []);
    if (type === 3) add(apply(substring, node, [0, limit - out.length]));
    const box = type === 1 && apply(test, block, [apply(tag, node, [])]);
    if (box) apart = true;
    if (type === 1 && node !== without) {
      const child = apply(first, node, []);
      if (node !== root && apply(matches, node, [omit])) {
        // A dot between two names is often hidden from a reader's voice.
        if (child && apply(kind, child, []) === 3 &&
            apply(test, separate, [apply(substring, child, [0, 8])])) apart = true;
      } else if (child) {
        node = child;
        continue;
      }
    }
    while (node !== root && !apply(next, node, [])) {
      node = apply(parent, node, []);
      if (apply(test, block, [apply(tag, node, [])])) apart = true;
    }
    node = node === root ? null : apply(next, node, []);
  }
  return out;
}
// Calls `take` with every line until it answers.
function lines(text, take) {
  let line = "";
  for (let i = 0; i <= text.length; i++) {
    if (i < text.length && text[i] !== "\n") { line += text[i]; continue; }
    const found = line && take(line);
    if (found) return found;
    line = "";
  }
  return "";
}
const joined = (text, limit) => {
  let out = "";
  lines(text, (line) => {
    if (out.length + line.length + 3 <= limit) out += (out && " · ") + line;
  });
  return out;
};
const layouts = {
  google: {
    hits: '#search h3,#main h3,#rso h3,#search [role="heading"][aria-level="3"]',
    // `data-snhf` marks only the head of a result. What the page says of it
    // stands in the boxes beside that one.
    card: ".g,.MjjYud,.Gx5Zad,.tF2Cxc,.Ww4FFb,.ezO2md,[data-snc]",
    snippet: ".VwiC3b,.IsZvec,[data-sncf],.aCOpRe,.st,.ITZIwc",
    site: ".VuuXrf,.notranslate span",
    icon: '.XNo5Ab img,.eqA2re img,.notranslate img,a img[src^="data:image/"],a img',
  },
  bing: {
    hits: "#b_results .b_algo h2 a[href]",
    card: ".b_algo",
    snippet: ".b_caption p,.b_snippet",
    site: ".tptt",
    icon: ".b_tpcn img,.b_favicon img,img.b_circleImage",
  },
  brave: {
    hits: '.snippet[data-type="web"] a.heading-serpresult,.snippet[data-type="web"] a.l1,.snippet[data-type="web"] a:has(.search-snippet-title)',
    card: ".snippet",
    snippet: ".snippet-description,.snippet-content .content,.snippet-content",
    site: ".site-name-content .desktop-small-semibold,.site-name",
    icon: '.site-wrapper img,.favicon img,img.favicon,img[src*="imgs.search.brave.com"]',
  },
  duckduckgo: {
    hits: '[data-testid="result"] :is(h2,h3,[role="heading"]) a[href],article a[data-testid="result-title-a"][href],article[data-testid="result"] a[href]:has(> h2),.result:not(.result--ad) a.result__a',
    card: "article,.result",
    snippet: '[data-result="snippet"],[data-testid="result-snippet"],.result__snippet',
    site: '[data-testid="result-extras-sitename"],[data-testid="result-extras-url-link"] span',
    icon: 'img[src*="icons.duckduckgo.com"],img[data-src*="icons.duckduckgo.com"],.result__icon img,[data-testid*="favicon"] img',
  },
};
const hitAt = Document.prototype.elementFromPoint;
const styleOf = get(HTMLElement.prototype, "style");
const setStyle = CSSStyleDeclaration.prototype.setProperty;
const computed = globalThis.getComputedStyle;
const number = Number.parseFloat;
function cleanTile(img) {
  // Hide the paint of every wrapper that holds only this picture (with its
  // pseudo-elements and the badges beside it), leaving its box in flow. Never
  // hide a whole grid or a neighbouring tile.
  const box = apply(parent, img, []);
  const alone = (node) => !apply(item, apply(many, node, ["img"]), [1]);
  const tile = within(img, "figure,article,.tile--img,.tile--vid,[data-docid]");
  if (apply(computed, globalThis, [img]).visibility !== "visible") return false;
  let node = img;
  for (let depth = 0; node && depth < 5; depth++) {
    if (apply(kind, node, []) !== 1 || within(node, "main,body,html") === node) break;
    const style = apply(styleOf, node, []);
    const set = (key, value) => apply(setStyle, style, [key, value, "important"]);
    set("transition", "none");
    set("animation", "none");
    set("border-radius", "0");
    set("border-color", "transparent");
    set("box-shadow", "none");
    set("outline", "none");
    set("filter", "none");
    set("opacity", "1");
    set("clip-path", "none");
    set("mask-image", "none");
    set("mix-blend-mode", "normal");
    if (node === img) {
      set("pointer-events", "auto");
      set("visibility", "visible");
      set("transform", "none");
    } else if ((node === box || node !== tile) && alone(node)) {
      set("visibility", "hidden");
    }
    if (node === tile || (!tile && node === box)) break;
    node = apply(parent, node, []);
  }
  return true;
}
// A grid can move between reads. Count early loads for the whole document.
let eager = 0;
// Siblings share most of their ancestors. Cache the exclusion decision only
// for this synchronous read. The page can change between probes.
function exclusion(selector) {
  const cache = new Cache();
  function skip(node, depth = 0) {
    if (!node || apply(kind, node, []) !== 1) return false;
    if (depth >= 64) return true;
    const known = apply(lookup, cache, [node]);
    if (known !== undefined) return known;
    const blocked = apply(matches, node, [selector]) || skip(apply(parent, node, []), depth + 1);
    apply(remember, cache, [node, blocked]);
    return blocked;
  }
  return skip;
}
function results(engine, tileLimit) {
  const omit = exclusion(excluded);
  const find = (selector) => apply(findOne, doc, [selector]);
  const wall = find(
    'form#captcha-form,#challenge-form,.cf-turnstile,#anomaly-modal,iframe[src*="/recaptcha/api2/bframe"],iframe[src*="hcaptcha.com/captcha"]',
  );
  if (wall && !within(wall, '[hidden],[aria-hidden="true"]'))
    return "0<main><p>captcha</p></main>";
  const consent = "0<main><p>Before you continue</p></main>";
  if (engine === "google") {
    const dialog = find('#xe7COe[role="dialog"][aria-modal="true"]');
    if (dialog && !within(dialog, hiddenText) &&
        select(dialog, "button#W0wltc") && select(dialog, "button#L2AGLb"))
      return consent;
    const forms = apply(all, doc, ['form[action^="https://consent.google.com/"]']);
    for (let i = 0; i < 8; i++) {
      const form = apply(item, forms, [i]);
      if (!form) break;
      if (!within(form, hiddenText)) return consent;
    }
  }
  const modals = apply(all, doc, ['dialog[open],[role="dialog"][aria-modal="true"]']);
  for (let i = 0; i < 8; i++) {
    const modal = apply(item, modals, [i]);
    if (!modal) break;
    if (within(modal, hiddenText)) continue;
    const message = words(modal, 2048);
    if (engine === "google" && (
      (apply(test, /rechazar todo/i, [message]) && apply(test, /aceptar todo/i, [message])) ||
      apply(test, /before you continue|antes de (?:continuar|ir) a google|avant de continuer|avant d['’]accéder à|tout accepter|accept all|zanim przejdziesz|zaakceptuj wszystko|alle akzeptieren/i, [message])))
      return consent;
    if (apply(test, /sign in to continue|log in to continue/i, [message]))
      return "0<main><h1>Sign in</h1></main>";
    if (
      apply(
        test,
        /captcha|verify (?:you are|you're) human|before you continue|accept all|consent/i,
        [message],
      )
    )
      return "0<main><p>" + escape(message) + "</p></main>";
  }
  const layout = layouts[engine];
  // A tab can still contain the previous results while its grid loads.
  const images = apply(test, /[?&](?:ia=images|udm=2|tbm=isch)(?:&|$)/, [location.search]);
  const videos = apply(test, /[?&](?:ia=videos|udm=7|tbm=vid)(?:&|$)/, [location.search]);
  let pending = 0, clipped = 0;
  function clip(img) {
    if (!(clipped < tileLimit) || !img || (!images && !videos)) return "";
    const r = apply(bounds, img, []);
    const w = innerWidth, h = innerHeight;
    if (typeof w !== "number" || typeof h !== "number" ||
        !(w > 0 && h > 0 && w <= 4096 && h <= 4096)) return "";
    if (r.left < 0 || r.top < 0 || r.right > w || r.bottom > h ||
        r.width < 48 || r.height < 36 || scrollX !== 0 || scrollY !== 0) return "";
    if (!apply(complete, img, [])) {
      if (pending + clipped >= tileLimit ||
          apply(computed, globalThis, [img]).visibility !== "visible") return "";
      // A grid that has never been shown may never start lazy loads.
      if (loading && apply(loading.get, img, []) === "lazy") {
        if (eager >= tileLimit) return "";
        eager++;
        apply(loading.set, img, ["eager"]);
      }
      pending++;
      return "";
    }
    if (apply(naturalWidth, img, []) < 32 || !cleanTile(img)) return "";
    const clean = apply(bounds, img, []);
    // Borders and padding still occupy space, even with their paint removed.
    const style = apply(computed, globalThis, [img]);
    const inset = (a, b) => (number(a) || 0) + (number(b) || 0);
    const x = ceil(clean.left + inset(style.borderLeftWidth, style.paddingLeft));
    const y = ceil(clean.top + inset(style.borderTopWidth, style.paddingTop));
    const right = floor(clean.right - inset(style.borderRightWidth, style.paddingRight));
    const bottom = floor(clean.bottom - inset(style.borderBottomWidth, style.paddingBottom));
    if (x < 0 || y < 0 || right > w || bottom > h || right-x < 48 || bottom-y < 36 ||
        scrollX !== 0 || scrollY !== 0) return "";
    // A promotion or floating button can touch just one edge.
    for (let i = 0; i <= 4; i++) {
      const px = x + 1 + (right - x - 2) * i / 4;
      for (let j = 0; j <= 4; j++) {
        const py = y + 1 + (bottom - y - 2) * j / 4;
        if (apply(hitAt, doc, [px, py]) !== img) return "";
      }
    }
    clipped++;
    return ' data-result-clip="' + w + ',' + h + ',' + x + ',' + y + ',' + right + ',' + bottom + '"';
  }
  // A single malformed card (e.g. an SVG image with no HTML image
  // getters) must not abort the document snapshot.
  // An opaque link has no origin for an icon lookup. Keep only the
  // renderer's already decoded square pixels, never start an image load.
  let raster, undrawn = 0;
  function siteMark(img) {
    if (!img || within(img, unseen)) return "";
    try {
      if (!apply(complete, img, [])) {
        // One that lies in the page itself is there in a moment.
        if (apply(test, near, [attribute(img, "src")])) undrawn++;
        return "";
      }
      const w = apply(naturalWidth, img, []);
      const h = apply(get(HTMLImageElement.prototype, "naturalHeight"), img, []);
      if (w !== h || w < 12 || w > 128) return "";
      if (!raster) {
        const surface = apply(Document.prototype.createElement, doc, ["canvas"]);
        surface.width = surface.height = 32;
        raster = surface.getContext("2d", {willReadFrequently:true});
      }
      raster.clearRect(0, 0, 32, 32);
      raster.drawImage(img, 0, 0, 32, 32);
      const rgba = raster.getImageData(0, 0, 32, 32).data;
      return "data:application/x-zephium-rgba32;base64," + btoa(apply(String.fromCharCode, null, rgba));
    } catch {
      raster = null;
      return "";
    }
  }
  // A large picture that lies in the page, cut to the small square a row has
  // room for, or all of what is sold on the white of a shop.
  function thumb(img, whole) {
    if (!img || !apply(test, near, [attribute(img, "src")])) return "";
    try {
      if (!apply(complete, img, [])) return void undrawn++ || "";
      const w = apply(naturalWidth, img, []);
      const h = apply(get(HTMLImageElement.prototype, "naturalHeight"), img, []);
      const side = w < h ? w : h;
      if (side < 60) return "";
      const by = whole ? 240 / (w < h ? h : w) : 104 / side;
      const scale = by < 1 ? by : 1;
      const easel = apply(Document.prototype.createElement, doc, ["canvas"]);
      const [wide, high] = whole ? [w, h] : [side, side];
      easel.width = ceil(wide * scale);
      easel.height = ceil(high * scale);
      const paint = easel.getContext("2d");
      paint.fillStyle = "#fff";
      paint.fillRect(0, 0, easel.width, easel.height);
      paint.drawImage(img, (w - wide) / 2, (h - high) / 2, wide, high, 0, 0, easel.width, easel.height);
      return easel.toDataURL("image/jpeg", whole ? 0.8 : 0.7);
    } catch {
      return "";
    }
  }
  // What the page knows of its pictures stands in its last scripts.
  let scripts;
  const lately = () => {
    if (scripts) return scripts;
    scripts = [];
    const found = apply(all, doc, ["script:not([src])"]);
    let end = 0;
    while (apply(item, found, [end]) && end < 2000) end++;
    for (let i = end - 1; i >= 0 && scripts.length < 24; i--) {
      const text = apply(first, apply(item, found, [i]), []);
      scripts[scripts.length] = text ? apply(substring, text, [0, 600000]) : "";
    }
    return scripts;
  };
  // Pictures are told apart by a name in the lists of the page: what is in
  // view, what is close and what is far down.
  let later;
  function listed(id) {
    if (later === undefined) {
      later = [];
      const all = lately();
      for (let i = 0; later.length < 3 && i < all.length; i++)
        for (const list of [/google\.pim=(\{[^{}]*\})/, /google\.ldi=(\{[^{}]*\})/, /google\.ldilf=(\{[^{}]*\})/]) {
          const own = apply(test, list, [all[i]]);
          try { if (own) later[later.length] = apply(parseJson, null, [own[1]]); } catch {}
        }
    }
    for (let i = 0; id && i < later.length; i++) {
      const url = later[i] && apply(owns, later[i], [id]) ? later[i][id] : "";
      if (url && typeof url === "string") return url;
    }
    return "";
  }
  // How large the pictures of the thing itself are, by their own names.
  let large, whence;
  function sized(name) {
    if (large === undefined) {
      large = [];
      whence = [];
      const all = lately();
      for (let i = 0; i < all.length; i++) {
        const one = /"([\w-]{8,24}:?)",\["https:\/\/encrypted-tbn(\d)\.gstatic\.com\/images\?q\\{1,2}u003dtbn:([\w-]{20,400})(?:\\{1,2}u0026s(?:\\{1,2}u003d(\d{1,2}))?)?",(\d{2,4}),(\d{2,4})\]/g;
        for (let found; large.length < 200 && (found = apply(test, one, [all[i]]));)
          large[large.length] = found;
        const from = /"((?:[^"\\]|\\.){1,300})",\["([\w-]{8,24}:?)","(https:\/\/[^"\\]{8,1000})","[\w-]{8,24}:?",\d/g;
        for (let found; whence.length < 200 && (found = apply(test, from, [all[i]]));)
          whence[whence.length] = found;
      }
    }
    let page, title;
    for (let i = 0; name && !page && i < whence.length; i++)
      if (whence[i][2] === name) {
        page = whence[i][3];
        try { title = apply(parseJson, null, ['"' + whence[i][1] + '"']); } catch {}
      }
    for (let i = 0; name && i < large.length; i++) {
      const [, of, host, key, step, high, wide] = large[i];
      if (of === name) return {
        url: "https://encrypted-tbn" + host + ".gstatic.com/images?q=tbn:" + key + (step ? "&s=" + step : ""),
        width: +wide, height: +high, page, title,
      };
    }
  }
  const far = /^(?:https:)?\/\/(?!.*\/faviconV2\?)/, near = /^data:image\/(?:jpeg|png|webp);base64,/;
  // The picture a row shows of its page, never the mark of the site.
  function photo(card) {
    const all = apply(many, card, ["img"]);
    for (let i = 0; i < 12; i++) {
      const img = apply(item, all, [i]);
      if (!img) break;
      if (within(img, ".XNo5Ab,.eqA2re,.notranslate," + unseen) ||
          apply(test, /(?:^|[\s;])(?:width|height):\s*[1-4]?\dpx/, [attribute(img, "style")])) continue;
      // What is drawn lags behind what the page just gave it.
      const told = [attribute(img, "src"), apply(currentSrc, img, []), attribute(img, "data-src"),
        listed(attribute(img, "id")), listed(attribute(img, "data-iid"))];
      for (let j = 0; j < 5; j++)
        if (told[j].length <= 2048 && apply(test, far, [told[j]])) return told[j];
      for (let j = 0; j < 5; j++)
        if (told[j].length <= 24576 && apply(test, near, [told[j]])) return told[j];
      return "";
    }
    return "";
  }
  // What a page of results says of one row.
  function about({ link, card, clock, kind }, title, href) {
    // The cited path is display text, frequently shortened or translated.
    // Only a separate, complete target may replace an opaque navigation.
    const deferred = apply(test, /^(?:https:\/\/www\.google\.com)?\/goto\?url=CAES/, [href]);
    const page = kind === "page";
    const img = select(link, ".MgUUmf img") || select(link, page ? "img" : ".XNo5Ab,.eqA2re img") || select(card, layout.icon);
    const icon = deferred ? siteMark(img) : page &&
      (attribute(img, "data-src") || (img && apply(currentSrc, img, [])) || attribute(img, "src")) || "";
    const cite = deferred && page && select(link, "cite,[itemprop=url],[data-attrid=breadcrumb]");
    const line = cite && !omit(cite) && words(cite, 241, null, hiddenText);
    const direct = deferred && (attribute(link, "data-href") || attribute(link, "data-url"));
    const siteNode = page && ((deferred &&
      select(link, "[itemprop=publisher],[data-attrid=source],.VuuXrf,.notranslate span")) || select(card, layout.site));
    const site = siteNode && !omit(siteNode) ? words(siteNode, 100, null, hiddenText) : "";
    // Beside its title a video or a post names who made it, where and when.
    // Among videos only that stands on a line of its own, under what is said.
    const maker = !page && select(card, ".gqF9jc");
    let beside = "";
    for (let i = 0; !page && !beside && i < 2; i++) {
      let named = false;
      lines(parts(maker || (i ? card : link), 2048), (text) => {
        const own = !named && apply(cut, text, [0, 300]) === title;
        if (own) named = true;
        else if (text !== clock && apply(test, /[\p{L}\p{N}]/u, [text]) && beside.length + text.length < 300) beside += (beside && " · ") + text;
      });
    }
    // Below the passage: how people rate it, what it costs, who answered.
    // What it cost before is there twice, once for a reader's voice.
    const before = unseen + ",:has(>.V8fWH+[aria-hidden=true])";
    const extra = page ? joined(parts(select(card, '[data-sncf="2"]'), 600, null, before), 300) : "";
    // The link to read on belongs to the page, not to its words.
    const more = hiddenText + ",a[aria-describedby]";
    const said = select(card, ".VwiC3b,.IsZvec,.ITZIwc,.aCOpRe,.st") || select(card, '[data-sncf="1"]');
    let passage = said && !omit(said) ? joined(parts(said, 1024, null, more), 1024) : "";
    // Names of links beside each other are no passage.
    if (!passage && page) lines(parts(card, 4096, link, more + ",a[href]"), (text) => {
      if (text.length >= 40 && text.length > passage.length && text.length <= 1024 &&
          apply(test, /\S \S+ \S+ \S/, [text])) passage = text;
    });
    const picture = photo(card), inline = apply(test, near, [picture]);
    const attr = (name, value, most) =>
      value && value.length <= most ? '" data-result-' + name + '="' + escape(value) : "";
    let out = '<article><h2><a href="' + escape(href) +
      attr("address", line, 240) +
      (direct && apply(test, /^https:\/\//, [direct]) ? attr("direct", direct, 2048) : "") +
      (page ? "" : attr("kind", kind, 8)) +
      attr("line", beside, 300) +
      attr("note", extra, 300) +
      attr("duration", clock && apply(test, /[\d:]+/, [clock])[0], 12) +
      (inline ? attr("still", picture, 24576) : "") +
      '" data-result-site="' + escape(site) +
      '" data-result-icon="' + (icon.length <= 16384 ? escape(icon) : "invalid:") +
      '">' + escape(title) + "</a></h2><p>" + escape(passage) + "</p>";
    const whole = page && within(card, ".MjjYud,.g");
    const sub = whole && apply(item, apply(many, whole, [layout.hits]), [0]);
    const ways = sub && within(sub, "a[href]") === link && apply(many, whole, [
      '.sitelinks a[href],table a[href],[data-testid*="sitelink"] a[href]',
    ]);
    for (let j = 0; ways && j < 8; j++) {
      const a = apply(item, ways, [j]);
      if (!a) break;
      const url = attribute(a, "href");
      if (url && url.length <= 2048 && !omit(a))
        out += '<a href="' + escape(url) + '">' + escape(words(a, 200, null, null, true)) + "</a>";
    }
    out += "</article>";
    if (picture && !inline)
      out += '<a href="' + escape(href) + '"><img src="' + escape(picture) + '" alt=""></a>';
    return out;
  }
  const hits = images || (videos && engine !== "google") ? null : apply(all, doc, [layout.hits]);
  const mixed = engine === "google" && hits;
  // What a row is, and the widest box that holds no other row.
  function row(hit) {
    // A part of the place in the row above is named one step lower.
    if (omit(hit) || (mixed && attribute(hit, "aria-level") === "4")) return null;
    // Older pages put the link one level inside the heading. Never
    // attribute unrelated text or an adjacent link to its title.
    const outer = within(hit, "a[href]");
    const link = outer || (engine === "google" && select(hit, ":scope > a[href]:only-child"));
    if (!link || (!outer && omit(link))) return null;
    if (!mixed) return { link, outer, card: within(hit, layout.card) || link, kind: "" };
    let card = link;
    for (let i = 0; i < 12 && within(card, '.MjjYud,[data-snc],[role="listitem"]') !== card; i++) {
      const up = apply(parent, card, []);
      if (!up || apply(kind, up, []) !== 1 || within(up, "#search,#rso,#main,main,body") === up ||
          apply(item, apply(many, up, [layout.hits]), [1])) break;
      card = up;
    }
    const clock = lines(parts(card, 2048, null, unseen), (line) =>
      apply(test, /^\s*\d{1,3}(?::[0-5]\d){1,2}\s*$/, [line]) && line);
    const page = within(link, ".yuRUbf");
    const listed = apply(tag, hit, []) !== "h3" && within(link, '[role="listitem"]');
    return { link, outer, card, clock,
      kind: page ? "page" : select(card, "atx-attribution") ? "post" :
        clock || select(card, "a.rIRoqf") ? "video" : listed || select(link, ".MgUUmf") ? "story" : "page" };
  }
  // A page of results can hold ten posts for every page. The pages are kept
  // first, then what was published, the videos and a few posts of each kind.
  const rows = new Cache(), taken = new Cache();
  const room = { page: 0, story: 0, video: 0, post: 0 };
  for (let i = 0; mixed && i < 160; i++) try {
    const hit = apply(item, hits, [i]);
    if (!hit) break;
    const found = row(hit);
    if (!found) continue;
    const list = found.kind === "post" && within(found.link, '[role="list"]');
    if (list) {
      const before = apply(lookup, taken, [list]) || 0;
      if (before >= 2) continue;
      apply(remember, taken, [list, before + 1]);
    }
    apply(remember, rows, [hit, found]);
    room[found.kind]++;
  } catch { continue; }
  let left = 20;
  const share = (count, most) => {
    const got = count < most ? count : most, fits = got < left ? got : left;
    left -= fits;
    return fits;
  };
  room.page = share(room.page, 20);
  room.story = share(room.story, 8);
  room.video = share(room.video, videos ? 20 : 6);
  room.post = share(room.post, 8);
  let html = "<main>",
    kept = 0;
  for (let i = 0; hits && i < (mixed ? 160 : 80) && kept < 20; i++) try {
    const hit = apply(item, hits, [i]);
    if (!hit) break;
    const found = mixed ? apply(lookup, rows, [hit]) : row(hit);
    if (!found || (mixed && !room[found.kind])) continue;
    const { link, outer, card } = found;
    if (
      select(card, ".b_adSlug,.ad-label,[data-text-ad],[data-ad-client]")
    )
      continue;
    const heading =
      engine === "brave"
        ? select(link, ".search-snippet-title,.title,h2,h3") || link
        : outer ? hit : link;
    const plain = !mixed || found.kind === "page";
    const title = plain ? words(heading, 300, null, null, heading === hit || heading === link)
        : apply(cut, lines(parts(heading, 1200), (line) => line), [0, 300]),
      href = attribute(link, "href");
    if (!title || !href || href.length > 2048) continue;
    if (mixed) {
      const row = about(found, title, href);
      if (html.length + row.length > 650000) continue;
      html += row;
      room[found.kind]--;
      kept++;
      continue;
    }
    const img = select(card, layout.icon);
    const icon = attribute(img, "data-src") || (img && apply(currentSrc, img, [])) || attribute(img, "src");
    const siteNode = select(card, layout.site);
    const site = siteNode && !omit(siteNode) ? words(siteNode, 100, null, hiddenText) : "";
    let article =
      '<article><h2><a href="' +
      escape(href) +
      '" data-result-site="' +
      escape(site) +
      '" data-result-icon="' +
      (icon.length <= 16384 ? escape(icon) : "invalid:") +
      '">' +
      escape(title) +
      "</a></h2>";
    article += "<p>" + escape(words(select(card, layout.snippet), 1024)) + "</p>";
    const sub = apply(many, card, [
      '.sitelinks a[href],.b_vlist2 a[href],.b_deep a[href],table a[href],[data-testid*="sitelink"] a[href],.deep-results a[href]',
    ]);
    for (let j = 0; j < 8; j++) {
      const a = apply(item, sub, [j]);
      if (!a) break;
      const url = attribute(a, "href");
      if (url && url.length <= 2048 && !omit(a))
        article +=
          '<a href="' + escape(url) + '">' + escape(words(a, 200, null, null, true)) + "</a>";
    }
    // UTF-8 needs at most three bytes per UTF-16 unit.
    if (html.length + article.length > 650000) continue;
    html += article + "</article>";
    kept++;
  } catch { continue; }
  // Only public links and image sources, never inline image bytes, scripts
  // or form values. Destination and ad checks still run in the parser.
  const media = videos ? null : apply(all, doc, [
    images ? '.tile--img img,[data-testid*="image"] img,[data-docid] img,[data-lpage] img,a[href*="imgres"] img,main img[alt],#search img[alt]' :
    'main a[href] img[alt],#search a[href] img[alt],#rso img[alt],.tile--img img,[data-testid*="image"] img,[data-docid] img',
  ]);
  const skip = '.result__icon,[data-testid*="favicon"],.XNo5Ab,.eqA2re,.notranslate';
  for (let i = 0, count = 0; media && i < 80 && count < 12; i++) try {
    const img = apply(item, media, [i]);
    if (!img) break;
    if (omit(img) || within(img, skip + ",figcaption")) continue;
    // A row's picture went with the row, and a face with its name.
    if (mixed && (select(within(img, '[role="listitem"]'), 'h3,[role="heading"]') || within(img, ".yuRUbf,[data-snc],a.rIRoqf"))) continue;
    const figure = images && within(img, '[data-testid="zci-images"] li figure');
    if (images && within(img, "button") && !figure &&
        !attribute(img, "data-iurl") && !within(img, "[data-lpage],[data-docid],.tile--img")) continue;
    const target = attribute(within(img, "a[href]"), "href");
    const tile = figure || within(img, '.tile--img,[data-testid="image-result"],[data-testid="image-tile"],[data-lpage],[data-docid]');
    let link = select(figure, 'figcaption a[href]') || select(tile, '.tile--img__title a[href],a.tile--img__title,[data-testid*="title"] a[href],a[data-testid*="title"][href]') ||
      select(tile, 'a[href^="http"]');
    // In an unlabelled grid the source can be beside the preview button.
    // Never borrow a link from the next tile.
    if (images && !target && !link && !tile) {
      let box = img;
      for (let depth = 0; depth < 4 && !link; depth++) {
        box = apply(parent, box, []);
        if (!box || apply(kind, box, []) !== 1 || within(box, "main,body") === box) break;
        if (apply(item, apply(many, box, ["img"]), [1])) break;
        const links = apply(many, box, ['a[href^="http"],a[href^="/l/?"]']);
        if (apply(item, links, [1])) break;
        link = apply(item, links, [0]);
      }
    }
    if (link && (omit(link) || within(link, skip))) continue;
    const href = attribute(tile, "data-lpage") || attribute(link, "href") || target;
    if ((images && !href) || href.length > 2048) continue;
    const shown = apply(currentSrc, img, []) || attribute(img, "src");
    let source = apply(test, /^(?:https?:)?\/\//i, [shown]) ? shown :
      attribute(img, "data-src") || attribute(img, "data-iurl") || attribute(tile, "data-iurl");
    // A grid may inline the thumbnail but link to the public original.
    if (images && engine === "google" && target.length <= 2048 &&
        apply(test, /^\/imgres\?/, [target]) && !apply(test, /^(?:https?:)?\/\//i, [source])) {
      const match = apply(test, /[?&]imgurl=([^&]+)/, [target]);
      if (match) {
        try { source = apply(decode, undefined, [match[1]]); } catch (_) { continue; }
      }
    }
    const heading = select(figure, "figcaption h3");
    const alt = attribute(heading, "title") || words(heading, 300) || attribute(img, "alt");
    const publisher = select(figure, "figcaption p");
    const site = attribute(publisher, "title") || words(publisher, 100);
    const size = apply(test, /^\s*(\d{1,5})\s*×\s*(\d{1,5})\s*$/, [words(select(figure, "img + span"), 24)]);
    if (!source || source.length > 2048 || alt.length > 300 ||
        !apply(test, /^(?:https?:)?\/\//i, [source]) ||
        apply(test, /favicon|\.ico(?:$|\?)|icons\.duckduckgo\.com/i, [source])) continue;
    const meta = clip(img) + (site && site.length <= 100 ? ' data-result-site="' + escape(site) + '"' : '') +
      (size ? ' data-result-size="' + size[1] + 'x' + size[2] + '"' : '');
    const picture = '<img src="' + escape(source) + '" alt="' + escape(alt) + '">';
    const row = href ? '<a href="' + escape(href) + '"' + meta + '>' + picture + '</a>' : picture;
    if (html.length + row.length > 650000) continue;
    html += row;
    if (images) kept++;
    count++;
  } catch { continue; }
  // Keep the title separate from the clock, channel and age even when
  // the tile has no heading link.
  if (videos) {
    const links = apply(all, doc, [
      'li > a[href]:has(> article h2),.tile--vid a[href],.tile--video a[href],[data-testid*="video"] a[href],a[data-testid*="video"][href],#search a[href]:has(h3),#search a[href]:has([role="heading"]),#search a[href*="youtube.com/watch"],main a[href*="youtube.com/watch"],g-video a[href],[data-vid] a[href]',
    ]);
    for (let i = 0; i < 80 && kept < 8; i++) try {
      const link = apply(item, links, [i]);
      if (!link) break;
      if (omit(link) || within(link, skip)) continue;
      const href = attribute(link, "href");
      const card = within(link, '.tile--vid,.tile--video,[data-testid="video-result"],g-video,[data-vid],.MjjYud') || link;
      const article = select(link, ':scope > article');
      const heading = select(link, 'h2,h3,[role="heading"],.tile__title,[data-testid*="title"]');
      const channel = select(article, 'h2 ~ div img + span') || select(card, '.tile__channel,.tile__source,[data-testid*="channel"],[itemprop="author"]');
      const views = words(select(article, 'h2 + div > span + span'), 48);
      const date = select(article, 'h2 + div > span:first-child') || select(card, 'time,.tile__date,[data-testid$="-age"],[data-testid*="date"]');
      const facts = { duration: "", age: words(date, 64), channel, date };
      const label = words(link, 300, facts);
      const title = attribute(heading, "title") || (heading && words(heading, 300, { duration: "", age: "", channel, date })) || label ||
        attribute(link, "aria-label") || attribute(select(link, "img"), "alt");
      const duration = words(select(article, 'img + span:has(svg)'), 12) || facts.duration || words(select(card, '.tile__duration,.tile__time,[data-testid*="duration"],[itemprop="duration"]'), 12);
      const site = words(channel, 100);
      const thumbnail = select(article, ":scope > div:first-child img") ||
        select(card, "img:not([src*='.ico'])");
      if (!href || href.length > 2048 || !title || title.length > 300 ||
          !apply(test, /^(?:(?:https?:)?\/\/|\/(?:url\?|l\/\?))/i, [href])) continue;
      html += '<article><h2><a href="' + escape(href) + '"' +
        clip(thumbnail) +
        (views ? ' data-result-views="' + escape(views) + '"' : '') +
        (duration ? ' data-result-duration="' + escape(duration) + '"' : '') +
        (site ? ' data-result-site="' + escape(site) + '"' : '') +
        (facts.age ? ' data-result-age="' + escape(facts.age) + '"' : '') +
        '>' + escape(title) + '</a></h2></article>';
      kept++;
    } catch { continue; }
  }
  const extras = images || videos ? null : apply(all, doc, [
    'aside a[href],#rhs a[href],main [data-testid*="video"] a[href],#search video a[href],#search a[href*="youtube.com/watch"],main [aria-label="Featured snippet"] a[href],#search .xpdopen .hgKElc a[href]',
  ]);
  for (let i = 0; extras && i < 40; i++) try {
    const a = apply(item, extras, [i]);
    if (!a) break;
    if (omit(a) || within(a, skip)) continue;
    const url = attribute(a, "href");
    if (!url || url.length > 2048) continue;
    const link = '<a href="' + escape(url) + '">' + escape(words(a, 300)) + '</a>';
    const feature = within(a, '[aria-label="Featured snippet"],.hgKElc');
    const row = feature
      ? '<section aria-label="Featured snippet"><p>' + escape(words(feature, 1024)) + '</p>' + link + '</section>'
      : within(a, "aside,#rhs") ? "<aside>" + link + "</aside>" : link;
    if (html.length + row.length > 650000) continue;
    html += row;
  } catch { continue; }
  if (!images && !videos && kept < (engine === "google" ? 1 : 2) && find('[aria-busy="true"],main [role="progressbar"]'))
    pending++;
  let told = "";
  if (!kept) {
    const challenge = find(
      'form#captcha-form,#challenge-form,.cf-turnstile,#anomaly-modal,iframe[src*="/recaptcha/"],iframe[src*="hcaptcha.com"]',
    );
    if (challenge) html += "<p>captcha</p>";
    const status =
      find('.b_no,#topstuff,#no-results,.no-results,[role="dialog"],main h1') ||
      find("main,body");
    const heading = words(find("main h1,h1"), 128);
    if (apply(test, /^(sign in|log in|login)( to continue)?$/i, [heading]))
      html += "<h1>" + escape(heading) + "</h1>";
    told = words(status, 2048);
    // Where nothing matches, the engine can leave its list empty without a
    // word. A list that holds something is only one not known here.
    const list = !told && find("#topstuff") && find("#rso");
    if (list && apply(ready, doc, []) === "complete" && !words(list, 64) && !select(list, "a[href],img"))
      told = "No results found";
    html += "<p>" + escape(told) + "</p>";
    html += "<p>" + escape(words(find("title"), 300)) + "</p>";
  }
  const offset = engine === "duckduckgo" && find('form input[name="s"]');
  const value = attribute(offset, "value");
  if (value && value.length <= 3)
    html +=
      '<form><input type="hidden" name="s" value="' +
      escape(value) +
      '"></form>';
  let answers = "";
  if (engine === "google" && !images && !videos) {
    try { answers = answerSnapshot(find, listed, sized, thumb, siteMark); } catch {}
  }
  if (answers) pending = 0;
  if (images) {
    let wall = "";
    try { wall = wallSnapshot(engine, find, lately, omit); } catch {}
    if (wall) return "0" + html + "</main>" + wall;
    if (apply(ready, doc, []) !== "complete") pending++;
  }
  if (videos && engine === "google" && !kept && apply(ready, doc, []) !== "complete") pending++;
  if (engine === "google" && !images && !videos) {
    const state = apply(ready, doc, []);
    // Pictures and prices come after their rows, and so do the hours of the
    // weather and of a shop. A first visit gets a page with nothing on it,
    // which then loads the real one.
    if (kept || answers) {
      // Places with a site of their own stand there before the others, which
      // tell that they are places.
      const named = ":has(.ZhosBf):has(.oYQBg)";
      // Airlines come one after another, and their marks after them.
      // What a company sells comes last of all.
      const house = apply(test, /"id":"kc:\/(?:organization|business)/, [answers]) && !apply(test, /"kind":"goods"/, [answers]);
      const early = state !== "complete" && (house || apply(test, /"airline":/, [answers]) ||
        find('#search a.ngTNl[href^="/goto?"]' + named) && !find("#search [role=button]" + named));
      if (state === "loading" || undrawn || early || apply(test, /"(?:hourly|week)":\[\]/, [answers])) return "0<!--filling-->" + html + "</main>" + answers;
    } else if (state === "loading" || !told) pending = 1;
    else if (!pending && state === "complete") return "0<!--settled-->" + html + "</main>";
  }
  return (pending ? "0<!--loading-->" : "0") + html + "</main>" + answers;
}
