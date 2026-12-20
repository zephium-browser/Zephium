// Zephium's own "Add to Zephium" stands where the store's "Add to Chrome"
// does, which WebKit shows disabled and WebView2 leaves live. The store also
// asks other browsers to switch to Chrome, in a banner over listings and a
// dialog under the header; both are hidden. The install control is found by
// its localized label and its place beside the extension title, with the
// legacy controller as a fallback, so it covers other languages and markup
// revisions. When no header control can be found the button falls back to a
// compact pill fixed inside the page viewport.
//
// The browser shows the button with `show` and learns of clicks from the
// `zephiumStore` handler on macOS, where this runs in a world of its own, or
// through `poll` on WebView2, where it shares the page's world. For the
// latter, everything used after document start is taken before page scripts
// run, the button lives in a closed shadow root, and only trusted clicks
// count.
//
// Requalify when the store changes its markup.
(() => {
  if (window !== top || location.protocol !== 'https:' ||
      location.hostname !== 'chromewebstore.google.com' || location.port) return;
  const key = '__zephium_store_v1__';
  if (Object.prototype.hasOwnProperty.call(window, key)) return;

  const call = Reflect.apply;
  const getter = (proto, name) => Object.getOwnPropertyDescriptor(proto, name).get;
  const setter = (proto, name) => Object.getOwnPropertyDescriptor(proto, name).set;
  const create = Document.prototype.createElement;
  const queryAll = Document.prototype.querySelectorAll;
  const queryEls = Element.prototype.querySelectorAll;
  const rects = Element.prototype.getClientRects;
  const later = setTimeout;
  const head = getter(Document.prototype, 'head');
  const root = getter(Document.prototype, 'documentElement');
  const body = getter(Document.prototype, 'body');
  const attach = Element.prototype.attachShadow;
  const setAttribute = Element.prototype.setAttribute;
  const removeAttribute = Element.prototype.removeAttribute;
  const getAttribute = Element.prototype.getAttribute;
  const append = Node.prototype.appendChild;
  const insertBefore = Node.prototype.insertBefore;
  const parent = getter(Node.prototype, 'parentNode');
  const nextSibling = getter(Node.prototype, 'nextSibling');
  const firstElementChild = getter(Element.prototype, 'firstElementChild');
  const tagName = getter(Element.prototype, 'tagName');
  const setText = setter(Node.prototype, 'textContent');
  const getText = getter(Node.prototype, 'textContent');
  const setDisabled = setter(HTMLButtonElement.prototype, 'disabled');
  const setHidden = setter(HTMLElement.prototype, 'hidden');
  const listen = EventTarget.prototype.addEventListener;
  const exec = RegExp.prototype.exec;
  const freeze = Object.freeze;
  const Observer = MutationObserver;
  const observe = Observer.prototype.observe;
  const handler = globalThis.webkit?.messageHandlers?.zephiumStore;
  const post = handler?.postMessage;

  const LISTING = /^\/detail\/(?:[^/]+\/)?([a-p]{32})$/;
  const ID = /^[a-p]{32}$/;
  // The store's own switch-to-Chrome banner and dialog stay hidden; the
  // native install button is hidden only when it is the one we replace.
  const PAGE_STYLE = '[jscontroller="o2G9me"], [jscontroller="h4ilFc"], ' +
    '[data-zephium-native] { display: none !important; }';
  // Every localized "Add to Chrome" / "Remove from Chrome" label the store
  // uses; matching is on the whole accessible text of the control.
  const STORE_LABEL = new RegExp(
    'add to chrome|remove from chrome|tambahkan ke chrome|hapus dari chrome|' +
    'ajouter à chrome|retirer de chrome|zu chrome hinzufügen|von chrome entfernen|' +
    'añadir a chrome|quitar de chrome|aggiungi a chrome|rimuovi da chrome|' +
    'adicionar ao chrome|remover do chrome|chrome에 추가|chrome에서 삭제|' +
    'chrome に追加|chrome から削除|添加到 chrome|添加至 chrome|从 chrome 中移除|' +
    'thêm vào chrome|xóa khỏi chrome|добавить в chrome|удалить из chrome|' +
    "chrome'a ekle|chrome’a ekle|chrome'dan kaldır|chrome’dan kaldır|" +
    'voeg toe aan chrome|verwijderen uit chrome|dodaj do chrome|usuń z chrome|' +
    'lägg till i chrome|ta bort från chrome|tilføj til chrome|fjern fra chrome|' +
    'lisää chromeen|poista chromesta|přidat do chrome|odebrat z chrome|' +
    'pridať do chrome|odstrániť z chrome|προσθήκη στο chrome|αφαίρεση από chrome|' +
    'dodaj u chrome|ukloni iz chrome|chrome में जोड़ें|chrome से हटाएं|' +
    'เพิ่มลงใน chrome|นำออกจาก chrome|add to chrome|remove from chrome',
    'i',
  );
  // The store's Material filled button, through the same theme properties.
  const BUTTON_STYLE = `
    :host { display: inline-block; vertical-align: middle; }
    :host([data-fallback]) {
      position: fixed;
      right: 16px;
      bottom: 16px;
      z-index: 2147483646;
      display: block;
      width: max-content;
      max-width: calc(100vw - 32px);
    }
    :host([hidden]) { display: none; }
    button {
      all: initial;
      position: relative;
      box-sizing: border-box;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      max-width: 100%;
      min-inline-size: 64px;
      block-size: var(--gm3-button-filled-container-height, 40px);
      margin-block: 4px;
      padding-inline: 24px;
      border-radius: 9999px;
      background-color: var(--gm3-button-filled-container-color, var(--gm3-sys-color-primary, #0b57d0));
      color: var(--gm3-button-filled-label-text-color, var(--gm3-sys-color-on-primary, #fff));
      font-family: var(--gm3-button-filled-label-text-font, "Google Sans Flex", "Google Sans Text", "Google Sans", Roboto, Arial, sans-serif);
      font-size: var(--gm3-button-filled-label-text-size, .875rem);
      font-weight: var(--gm3-button-filled-label-text-weight, 500);
      line-height: 1.25rem;
      white-space: nowrap;
      cursor: pointer;
      user-select: none;
      -webkit-user-select: none;
      transition: box-shadow .2s;
    }
    button::after {
      content: "";
      position: absolute;
      inset: 0;
      border-radius: inherit;
      background: currentColor;
      opacity: 0;
      pointer-events: none;
    }
    button:hover { box-shadow: 0 1px 2px rgba(0, 0, 0, .3), 0 1px 3px 1px rgba(0, 0, 0, .15); }
    button:hover::after { opacity: .08; }
    button:active::after { opacity: .1; }
    button:focus-visible {
      outline: 3px solid var(--gm3-sys-color-secondary, #00639b);
      outline-offset: 2px;
    }
    button:disabled {
      background-color: rgba(var(--gm3-sys-color-on-surface-rgb, 31, 31, 31), .12);
      color: rgba(var(--gm3-sys-color-on-surface-rgb, 31, 31, 31), .38);
      box-shadow: none;
      cursor: default;
    }
    button:disabled::after { opacity: 0; }
  `;

  let state = null;
  let clicked = null;
  let host = null;
  let button = null;
  let styled = false;
  let shown = null;
  let seen = null;
  let hiddenNative = null;

  const listing = () => call(exec, LISTING, [location.pathname])?.[1] ?? null;

  const click = event => {
    if (!event.isTrusted || state === null || state.kind === 'adding') return;
    const id = listing();
    if (id !== state.id) return;
    if (post) call(post, handler, [id]);
    else clicked = id;
  };

  const build = () => {
    host = call(create, document, ['div']);
    call(setAttribute, host, ['data-zephium-store', '']);
    const shadow = call(attach, host, [{mode: 'closed'}]);
    const style = call(create, document, ['style']);
    call(setText, style, [BUTTON_STYLE]);
    button = call(create, document, ['button']);
    call(listen, button, ['click', click]);
    call(append, shadow, [style]);
    call(append, shadow, [button]);
  };

  const render = () => {
    if (host === null) return;
    const visible = state !== null && state.id === listing() ? state : null;
    if (visible === shown) return;
    shown = visible;
    call(setHidden, host, [visible === null]);
    if (visible === null) return;
    call(setText, button, [visible.label]);
    call(setDisabled, button, [visible.kind === 'adding']);
  };

  const isVisible = el => call(rects, el, []).length > 0;
  // The native action we hid stays the anchor across later updates, even
  // though it no longer has a box while `data-zephium-native` hides it.
  const present = el => el === hiddenNative || isVisible(el);
  const textOf = el => (
    (call(getAttribute, el, ['aria-label']) ?? '') + ' ' +
    (call(getAttribute, el, ['title']) ?? '') + ' ' +
    (call(getText, el, []) ?? '')
  ).replace(/\s+/g, ' ').trim();
  const isButton = el => {
    const tag = call(tagName, el, []);
    return tag === 'BUTTON' || call(getAttribute, el, ['role']) === 'button';
  };
  const matchesStoreAction = el => isButton(el) && STORE_LABEL.test(textOf(el));
  const buttonsIn = el => call(queryEls, el, ['button, [role="button"], a[role="button"]']);

  // Prefer the install/remove control sitting beside the visible listing
  // title; the header is the nearest ancestor of the title that holds one.
  const headerAction = () => {
    const headings = call(queryAll, document, ['h1']);
    for (let i = 0; i < headings.length; i++) {
      if (!isVisible(headings[i])) continue;
      let scope = call(parent, headings[i], []);
      for (let depth = 0; depth < 6 && scope && scope !== document.body; depth++) {
        const candidates = buttonsIn(scope);
        for (let j = 0; j < candidates.length; j++) {
          const candidate = candidates[j];
          if (present(candidate) && matchesStoreAction(candidate)) return candidate;
        }
        scope = call(parent, scope, []);
      }
      break;
    }
    return null;
  };

  // Any visible localized store action button, for headers whose title is
  // not an h1.
  const visibleAction = () => {
    const candidates = call(queryAll, document, ['button, [role="button"], a[role="button"]']);
    for (let i = 0; i < candidates.length; i++) {
      if (present(candidates[i]) && matchesStoreAction(candidates[i])) return candidates[i];
    }
    return null;
  };

  // The store keeps listings it left in the document, hidden; the legacy
  // controller still marks the action container on older markup.
  const legacyAnchor = () => {
    const anchors = call(queryAll, document, ['[jscontroller="ri2s0b"]']);
    let last = null;
    for (let i = anchors.length - 1; i >= 0; i--) {
      if (present(anchors[i])) return anchors[i];
      last ??= anchors[i];
    }
    return last;
  };

  // Where the host stands: beside the native action, inside the legacy
  // anchor, after the listing title, or fixed inside the page viewport.
  const placement = () => {
    const native = headerAction() ?? visibleAction();
    if (native) {
      return {kind: 'after', anchor: native, hide: native};
    }
    const legacy = legacyAnchor();
    if (legacy) {
      const child = call(firstElementChild, legacy, []);
      return {kind: 'append', anchor: legacy, hide: child ?? legacy};
    }
    const headings = call(queryAll, document, ['h1']);
    for (let i = 0; i < headings.length; i++) {
      if (!isVisible(headings[i])) continue;
      const holder = call(parent, headings[i], []) ?? call(body, document, []);
      return {kind: 'append', anchor: holder, hide: null};
    }
    return {kind: 'fallback', anchor: call(body, document, []) ?? call(root, document, []), hide: null};
  };

  const clearHidden = () => {
    if (hiddenNative !== null) {
      call(removeAttribute, hiddenNative, ['data-zephium-native']);
      hiddenNative = null;
    }
  };

  const update = () => {
    if (!styled) {
      const target = call(head, document, []) ?? call(root, document, []);
      if (target) {
        const style = call(create, document, ['style']);
        call(setText, style, [PAGE_STYLE]);
        call(append, target, [style]);
        styled = true;
      }
    }
    if (state !== null) {
      const spot = placement();
      if (hiddenNative !== null && hiddenNative !== spot.hide) clearHidden();
      if (spot.hide) {
        call(setAttribute, spot.hide, ['data-zephium-native', '']);
        hiddenNative = spot.hide;
      }
      if (host === null) build();
      if (spot.kind === 'after') {
        call(removeAttribute, host, ['data-fallback']);
        const holder = call(parent, spot.anchor, []);
        if (holder && (call(parent, host, []) !== holder ||
            call(nextSibling, spot.anchor, []) !== host)) {
          call(insertBefore, holder, [host, call(nextSibling, spot.anchor, [])]);
        }
      } else if (spot.kind === 'append') {
        call(removeAttribute, host, ['data-fallback']);
        if (spot.anchor && call(parent, host, []) !== spot.anchor) {
          call(append, spot.anchor, [host]);
        }
      } else {
        call(setAttribute, host, ['data-fallback', '']);
        if (spot.anchor && call(parent, host, []) !== spot.anchor) {
          call(append, spot.anchor, [host]);
        }
      }
    } else {
      clearHidden();
    }
    render();
    // Moving between listings may only hide one page and show another.
    const current = listing();
    if (current !== seen) {
      seen = current;
      for (const delay of [100, 500, 1500]) later(update, delay);
    }
  };

  const show = next => {
    if (typeof next !== 'object' || next === null) return;
    const {id, kind, label} = next;
    if (typeof id !== 'string' || call(exec, ID, [id]) === null ||
        (kind !== 'add' && kind !== 'adding' && kind !== 'remove') ||
        typeof label !== 'string' || label.length === 0 || label.length > 200) return;
    state = freeze({id, kind, label});
    update();
  };

  const poll = () => {
    if (clicked !== null) {
      const id = clicked;
      clicked = null;
      return id;
    }
    return state === null ? '?' : '';
  };

  Object.defineProperty(window, key, {value: freeze({show, poll})});
  call(observe, new Observer(update), [document, {childList: true, subtree: true}]);
  update();
  if (post) call(post, handler, ['ready']);
})();
