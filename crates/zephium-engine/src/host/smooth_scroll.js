// Host-owned smooth wheel scrolling for page views. Discrete mouse-wheel
// notches scroll a little slower than Chromium's default and ease out over
// roughly 400 ms, matching the calmer feel of Firefox/Zen. Trackpad and
// horizontal gestures keep their native scrolling, and pages that handle the
// wheel themselves (they call preventDefault first) are left alone.
(function () {
  'use strict';
  var key = '__zephium_smooth_scroll_v1__';
  if (Object.prototype.hasOwnProperty.call(globalThis, key)) return;
  try {
    Object.defineProperty(globalThis, key, { value: true });
  } catch (_) {
    return;
  }

  var WHEEL_SPEED = 0.55;
  var EASE_TAU_MS = 90;
  var DISCRETE_THRESHOLD = 50;
  var MAX_FRAME_MS = 33;
  var STOP_PX = 0.4;

  var apply = Reflect.apply;
  var getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
  var getComputedStyle = window.getComputedStyle;
  var requestFrame = window.requestAnimationFrame;
  var cancelFrame = window.cancelAnimationFrame;
  var elementProto = Element.prototype;
  var elementScrollTo = elementProto.scrollTo;
  var scrollTopGetter = getOwnPropertyDescriptor(elementProto, 'scrollTop').get;
  var scrollHeightGetter = getOwnPropertyDescriptor(elementProto, 'scrollHeight').get;
  var clientHeightGetter = getOwnPropertyDescriptor(elementProto, 'clientHeight').get;
  var scrollingElementGetter = getOwnPropertyDescriptor(Document.prototype, 'scrollingElement').get;
  var addEventListener = EventTarget.prototype.addEventListener;

  function scrollingElement() {
    try {
      return apply(scrollingElementGetter, document, []) || document.documentElement;
    } catch (_) {
      return document.documentElement;
    }
  }

  function readTop(el) {
    try {
      return apply(scrollTopGetter, el, []);
    } catch (_) {
      return 0;
    }
  }

  function writeTop(el, top) {
    try {
      apply(elementScrollTo, el, [{ top: top, behavior: 'instant' }]);
    } catch (_) {
      try {
        el.scrollTop = top;
      } catch (_) {}
    }
  }

  function styleOf(el) {
    try {
      return getComputedStyle(el);
    } catch (_) {
      return null;
    }
  }

  function maxTop(el) {
    try {
      return Math.max(0, apply(scrollHeightGetter, el, []) - apply(clientHeightGetter, el, []));
    } catch (_) {
      return 0;
    }
  }

  function isScrollable(el, root) {
    if (el === root) return true;
    var style = styleOf(el);
    if (!style) return false;
    var overflowY = style.overflowY;
    if (overflowY !== 'auto' && overflowY !== 'scroll' && overflowY !== 'overlay') return false;
    return maxTop(el) > 1;
  }

  function elementOf(target) {
    if (!target) return null;
    if (target.nodeType === 1) return target;
    if (target.nodeType === 3) return target.parentElement;
    return null;
  }

  function parentOf(el) {
    if (el.parentElement) return el.parentElement;
    var root = el.getRootNode ? el.getRootNode() : null;
    return root && root.host ? root.host : null;
  }

  function chainFrom(start, root) {
    var chain = [];
    var el = start;
    var guard = 0;
    while (el && guard++ < 512) {
      if (el === root) {
        if (chain.indexOf(el) === -1) chain.push(el);
        return chain;
      }
      if (isScrollable(el, root)) chain.push(el);
      el = parentOf(el);
    }
    if (chain.indexOf(root) === -1) chain.push(root);
    return chain;
  }

  var states = new Map();
  var frame = 0;
  var lastTime = 0;

  function tick(time) {
    frame = 0;
    if (!states.size) return;
    var dt = lastTime ? Math.min(MAX_FRAME_MS, Math.max(4, time - lastTime)) : 16;
    lastTime = time;
    var alpha = 1 - Math.exp(-dt / EASE_TAU_MS);
    states.forEach(function (state, el) {
      var current = readTop(el);
      if (Math.abs(current - state.last) > 2) {
        // Another scroller moved this element (scrollbar drag, keyboard,
        // page code). Hand control back instead of fighting it.
        states.delete(el);
        return;
      }
      var remaining = state.target - current;
      if (Math.abs(remaining) <= STOP_PX) {
        writeTop(el, state.target);
        states.delete(el);
        return;
      }
      var max = maxTop(el);
      if (state.target < 0) state.target = 0;
      else if (state.target > max) state.target = max;
      remaining = state.target - current;
      var next = current + remaining * alpha;
      if (next < 0) next = 0;
      else if (next > max) next = max;
      writeTop(el, next);
      state.last = readTop(el);
      if (Math.abs(state.last - current) < 0.01) {
        state.stall = (state.stall || 0) + 1;
        if (state.stall >= 3) {
          states.delete(el);
          return;
        }
      } else {
        state.stall = 0;
      }
      if (Math.abs(state.target - state.last) <= STOP_PX) {
        writeTop(el, state.target);
        states.delete(el);
      }
    });
    if (states.size) frame = requestFrame(tick);
  }

  function ensureFrame() {
    if (frame) return;
    lastTime = 0;
    frame = requestFrame(tick);
  }

  function onWheel(event) {
    try {
      if (event.defaultPrevented) return;
      if (event.ctrlKey || event.metaKey) return;
      var dy = event.deltaY || 0;
      var dx = event.deltaX || 0;
      if (!dy || Math.abs(dx) > Math.abs(dy)) return;
      var delta = dy;
      if (event.deltaMode === 1) delta = dy * 16;
      else if (event.deltaMode === 2) delta = dy * (window.innerHeight || 800) * 0.85;
      else if (Math.abs(delta) < DISCRETE_THRESHOLD) return;

      var path = event.composedPath ? event.composedPath() : null;
      var start = elementOf(path && path.length ? path[0] : event.target);
      if (!start) return;
      if (start.closest && start.closest('select')) return;

      var root = scrollingElement();
      var chain = chainFrom(start, root);
      for (var i = 0; i < chain.length; i++) {
        var style = styleOf(chain[i]);
        if (style && style.scrollSnapType && style.scrollSnapType !== 'none') return;
      }

      var remaining = delta * WHEEL_SPEED;
      if (!isFinite(remaining) || remaining === 0) return;
      var direction = remaining > 0 ? 1 : -1;
      var consumed = false;
      for (var j = 0; j < chain.length && Math.abs(remaining) > 0.01; j++) {
        var el = chain[j];
        var state = states.get(el);
        var current = state ? state.target : readTop(el);
        var max = maxTop(el);
        var room = direction > 0 ? max - current : current;
        if (room <= 0.5) continue;
        var step = Math.min(Math.abs(remaining), room) * direction;
        var next = current + step;
        if (!state) {
          state = { target: next, last: readTop(el), stall: 0 };
          states.set(el, state);
        } else {
          state.target = next;
        }
        remaining -= step;
        consumed = true;
      }
      if (consumed) {
        event.preventDefault();
        ensureFrame();
      }
    } catch (_) {}
  }

  apply(addEventListener, window, ['wheel', onWheel, { passive: false }]);
  apply(addEventListener, document, [
    'visibilitychange',
    function () {
      if (document.hidden) {
        states.clear();
        if (frame) {
          cancelFrame(frame);
          frame = 0;
        }
      }
    },
    true,
  ]);
})();
