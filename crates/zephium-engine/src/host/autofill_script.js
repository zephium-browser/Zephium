(function () {
  "use strict";
  const KEY = "__ZEPHIUM_AF_KEY__";
  if (Object.prototype.hasOwnProperty.call(globalThis, KEY)) return;

  const apply = Reflect.apply;
  const defineProperty = Object.defineProperty;
  const getOwnProp = Object.getOwnPropertyDescriptor;
  const stringify = JSON.stringify;
  const inputValDesc = getOwnProp(HTMLInputElement.prototype, "value");
  const inputValGet = inputValDesc && inputValDesc.get;
  const inputValSet = inputValDesc && inputValDesc.set;
  const selectValDesc = getOwnProp(HTMLSelectElement.prototype, "value");
  const selectValGet = selectValDesc && selectValDesc.get;
  const selectValSet = selectValDesc && selectValDesc.set;
  const getRect = Element.prototype.getBoundingClientRect;
  const qsa = Document.prototype.querySelectorAll;
  const elQsa = Element.prototype.querySelectorAll;
  const addListener = EventTarget.prototype.addEventListener;
  const dispatchEvt = EventTarget.prototype.dispatchEvent;
  const NativeEvent = globalThis.Event;
  const NativeInputEvent = globalThis.InputEvent;
  const NativeMutationObserver = globalThis.MutationObserver;
  const getComputed = globalThis.getComputedStyle;
  const pushStateOrig = History.prototype.pushState;
  const replaceStateOrig = History.prototype.replaceState;

  const MAX_QUEUE = 16;
  const queue = [];
  const idMap = new WeakMap();
  const byId = new Map();
  let nextId = 1;
  let lastFocusedId = null;
  // True while a host-driven fill dispatches events, so the page's own input
  // handlers cannot re-open the suggestion list over the value just written.
  let filling = false;
  let suppressFocusId = null;
  let suppressFocusUntil = 0;
  let trackedPasswordEl = null;
  let trackedUsernameEl = null;
  let trackedCardForm = null;
  let lastSubmittedLoginSig = "";
  let lastSubmittedCardSig = "";

  const CVV_RE = /\b(cvv|cvc|csc|cid|cc-csc|security[-_\s]?code|card[-_\s]?code)\b/i;
  const SENSITIVE_FORM_RE =
    /(password|passwd|pwd|passcode|cc-|cc_|cardnumber|card[-_]?number|cardno|cvv|cvc|csc|cid|security[-_]?code|otp|2fa|mfa|totp|one[-_]?time|pin|captcha|csrf|xsrf|token|nonce|secret|ssn|nik|ktp|npwp|iban|search|query)/i;

  function enqueue(evt) {
    if (queue.length >= MAX_QUEUE) queue.shift();
    queue.push(evt);
  }

  function valOf(el) {
    try {
      if (el instanceof HTMLInputElement && inputValGet) return String(apply(inputValGet, el, []));
      if (el instanceof HTMLSelectElement && selectValGet) return String(apply(selectValGet, el, []));
    } catch (_) {}
    return "";
  }

  function setVal(el, value) {
    const text = String(value);
    filling = true;
    try {
      if (el instanceof HTMLInputElement && inputValSet) {
        apply(inputValSet, el, [text]);
      } else if (el instanceof HTMLSelectElement && selectValSet) {
        apply(selectValSet, el, [text]);
      } else {
        return false;
      }
      let inputEvent;
      try {
        inputEvent = NativeInputEvent
          ? new NativeInputEvent("input", {
              bubbles: true,
              composed: true,
              inputType: "insertReplacementText",
              data: text,
            })
          : new NativeEvent("input", { bubbles: true, composed: true });
      } catch (_) {
        inputEvent = new NativeEvent("input", { bubbles: true, composed: true });
      }
      apply(dispatchEvt, el, [inputEvent]);
      apply(dispatchEvt, el, [new NativeEvent("change", { bubbles: true })]);
      return true;
    } catch (_) {
      return false;
    } finally {
      filling = false;
    }
  }

  function isVisibleInput(el) {
    if (!(el instanceof HTMLInputElement || el instanceof HTMLSelectElement)) return false;
    if (!el.isConnected || el.disabled) return false;
    if (el instanceof HTMLInputElement && (el.readOnly || el.type === "hidden")) return false;
    try {
      const style = getComputed(el);
      if (!style || style.display === "none" || style.visibility === "hidden") return false;
      if (Number.parseFloat(style.opacity || "1") <= 0.01) return false;
      const rect = apply(getRect, el, []);
      if (!rect || rect.width < 2 || rect.height < 2) return false;
      return true;
    } catch (_) {
      return false;
    }
  }

  function fieldHint(el) {
    const ac = (el.getAttribute("autocomplete") || "").trim().toLowerCase();
    const name = (el.getAttribute("name") || "").trim().toLowerCase();
    const id = (el.getAttribute("id") || "").trim().toLowerCase();
    const ph = (el.getAttribute("placeholder") || "").trim().toLowerCase();
    const aria = (el.getAttribute("aria-label") || "").trim().toLowerCase();
    return { ac, name, id, ph, aria, combined: `${ac} ${name} ${id} ${ph} ${aria}` };
  }

  function isCvvField(el) {
    const h = fieldHint(el);
    return h.ac.includes("cc-csc") || CVV_RE.test(h.combined);
  }

  function ensureId(el) {
    let id = idMap.get(el);
    if (!id) {
      id = `f${nextId++}`;
      idMap.set(el, id);
      byId.set(id, el);
    }
    return id;
  }

  function containerOf(el) {
    if (el.form) return el.form;
    return el.closest('[role="dialog"], main, section, article, div') || document.body;
  }

  function inputsIn(root) {
    if (!root) return [];
    try {
      return Array.from(apply(elQsa, root, ["input, select"]));
    } catch (_) {
      return [];
    }
  }

  function findPasswordPeer(el) {
    const root = containerOf(el);
    const all = inputsIn(root);
    return all.find((cand) => cand instanceof HTMLInputElement && cand.type === "password" && isVisibleInput(cand)) || null;
  }

  function findUsernamePeer(passwordEl) {
    const root = containerOf(passwordEl);
    const all = inputsIn(root);
    const idx = all.indexOf(passwordEl);
    for (let i = idx - 1; i >= 0; i--) {
      const cand = all[i];
      if (!(cand instanceof HTMLInputElement) || !isVisibleInput(cand)) continue;
      if (cand.type === "email" || cand.type === "text" || cand.type === "tel") {
        const h = fieldHint(cand);
        if (isCvvField(cand) || h.ac.includes("cc-") || h.ac.includes("one-time-code")) continue;
        return cand;
      }
    }
    return null;
  }

  function classifyCardRole(el) {
    if (isCvvField(el)) return "cvv_ignore";
    const h = fieldHint(el);
    if (h.ac.includes("cc-number") || /(card[-_\s]?num|cc[-_\s]?num|pan\b)/i.test(h.combined)) return "cc-number";
    if (h.ac.includes("cc-name") || /(card[-_\s]?holder|name[-_\s]?on[-_\s]?card|cc[-_\s]?name)/i.test(h.combined)) return "cc-name";
    if (h.ac.includes("cc-exp-month") || /(exp[-_\s]?month|card[-_\s]?month|mm\b)/i.test(h.combined)) return "cc-exp-month";
    if (h.ac.includes("cc-exp-year") || /(exp[-_\s]?year|card[-_\s]?year|yyyy\b)/i.test(h.combined)) return "cc-exp-year";
    if (h.ac.includes("cc-exp") || /(expir|mm\s*\/\s*yy|cc[-_\s]?exp)/i.test(h.combined)) return "cc-exp";
    return null;
  }

  function luhnValid(raw) {
    const digits = raw.replace(/[\s-]+/g, "");
    if (!/^\d{13,19}$/.test(digits)) return false;
    let sum = 0;
    let dbl = false;
    for (let i = digits.length - 1; i >= 0; i--) {
      let d = digits.charCodeAt(i) - 48;
      if (dbl) {
        d *= 2;
        if (d > 9) d -= 9;
      }
      sum += d;
      dbl = !dbl;
    }
    return sum % 10 === 0;
  }

  function parseExpiry(raw) {
    const m = String(raw || "").trim().match(/^(\d{1,2})\s*[/\-]\s*(\d{2,4})$/);
    if (!m) return null;
    const month = Number.parseInt(m[1], 10);
    let year = Number.parseInt(m[2], 10);
    if (year < 100) year += 2000;
    if (month < 1 || month > 12 || year < 2000 || year > 2100) return null;
    return { month, year };
  }

  function classifyInput(el) {
    if (!(el instanceof HTMLInputElement) || !isVisibleInput(el)) return null;
    if (isCvvField(el)) return null;
    const type = (el.type || "text").toLowerCase();
    const h = fieldHint(el);
    if (type === "password") {
      trackedPasswordEl = el;
      trackedUsernameEl = findUsernamePeer(el);
      return { category: "password", fieldKey: "password" };
    }
    const cardRole = classifyCardRole(el);
    if (cardRole === "cvv_ignore") return null;
    if (cardRole) {
      trackedCardForm = containerOf(el);
      return { category: "payment", fieldKey: cardRole };
    }
    if (type === "email" || type === "text" || type === "tel") {
      if (h.ac.includes("username") || findPasswordPeer(el)) {
        const pw = findPasswordPeer(el);
        if (pw) {
          trackedPasswordEl = pw;
          trackedUsernameEl = el;
          return { category: "password", fieldKey: "username" };
        }
      }
    }
    if (type !== "text" && type !== "email" && type !== "tel" && type !== "url") return null;
    if (h.ac === "off" || h.ac === "false" || h.ac.includes("one-time-code")) return null;
    const rawKey = h.ac || h.name || h.id;
    if (!rawKey || rawKey === "q" || rawKey === "s" || SENSITIVE_FORM_RE.test(rawKey)) return null;
    return { category: "form", fieldKey: rawKey.slice(0, 64) };
  }

  function rectOf(el) {
    const r = apply(getRect, el, []);
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  function emitFocus(el) {
    const info = classifyInput(el);
    if (!info) {
      if (lastFocusedId !== null) {
        lastFocusedId = null;
        enqueue({ kind: "blur" });
      }
      return;
    }
    const id = ensureId(el);
    lastFocusedId = id;
    const prefix = info.category === "password" && info.fieldKey === "password" ? "" : valOf(el).slice(0, 64);
    enqueue({
      kind: "focus",
      fieldId: id,
      category: info.category,
      fieldKey: info.fieldKey,
      rect: rectOf(el),
      query: prefix,
    });
  }

  function captureContainer(root) {
    if (!root) return;
    const controls = inputsIn(root);
    // 1. Login candidate
    const pwEl = controls.find((c) => c instanceof HTMLInputElement && c.type === "password" && valOf(c).length > 0);
    if (pwEl) {
      const userEl = findUsernamePeer(pwEl) || trackedUsernameEl;
      const username = userEl ? valOf(userEl).trim() : "";
      const password = valOf(pwEl);
      const sig = `${username}\0${password.length}`;
      if (password.length > 0 && sig !== lastSubmittedLoginSig) {
        lastSubmittedLoginSig = sig;
        enqueue({ kind: "login_submit", username, password });
      }
    }

    // 2. Payment card candidate (EXPLICITLY NEVER reading CVV/CVC!)
    let pan = "";
    let cardholder = "";
    let expMonth = 0;
    let expYear = 0;
    for (const c of controls) {
      if (isCvvField(c)) continue;
      const role = classifyCardRole(c);
      const v = valOf(c).trim();
      if (!v) continue;
      if (role === "cc-number" && luhnValid(v)) pan = v;
      else if (role === "cc-name") cardholder = v;
      else if (role === "cc-exp") {
        const parsed = parseExpiry(v);
        if (parsed) {
          expMonth = parsed.month;
          expYear = parsed.year;
        }
      } else if (role === "cc-exp-month") {
        const m = Number.parseInt(v, 10);
        if (m >= 1 && m <= 12) expMonth = m;
      } else if (role === "cc-exp-year") {
        let y = Number.parseInt(v, 10);
        if (y > 0 && y < 100) y += 2000;
        if (y >= 2000 && y <= 2100) expYear = y;
      } else if (!pan && c instanceof HTMLInputElement && (c.type === "text" || c.type === "tel") && luhnValid(v)) {
        pan = v;
      }
    }
    if (pan && expMonth >= 1 && expMonth <= 12 && expYear >= 2000) {
      const digits = pan.replace(/[\s-]+/g, "");
      const sig = `${digits.slice(-4)}:${expMonth}:${expYear}:${cardholder}`;
      if (sig !== lastSubmittedCardSig) {
        lastSubmittedCardSig = sig;
        enqueue({
          kind: "card_submit",
          cardholderName: cardholder,
          pan: digits,
          expMonth,
          expYear,
        });
      }
    }

    // 3. General reusable form answers (strictly excluding sensitive fields)
    const entries = [];
    for (const c of controls) {
      if (!(c instanceof HTMLInputElement) || !isVisibleInput(c)) continue;
      if (isCvvField(c) || c.type === "password") continue;
      if (classifyCardRole(c)) continue;
      const type = (c.type || "text").toLowerCase();
      if (type !== "text" && type !== "email" && type !== "tel" && type !== "url") continue;
      const h = fieldHint(c);
      if (h.ac === "off" || h.ac === "false" || h.ac.includes("one-time-code")) continue;
      const key = (h.ac || h.name || h.id).slice(0, 64);
      const v = valOf(c).trim();
      if (!key || !v || v.length > 256 || SENSITIVE_FORM_RE.test(key) || luhnValid(v)) continue;
      entries.push({ fieldKey: key, value: v, inputType: type, autocomplete: h.ac });
      if (entries.length >= 16) break;
    }
    if (entries.length > 0) {
      enqueue({ kind: "form_submit", entries });
    }
  }

  function captureTrackedPending() {
    if (trackedPasswordEl && valOf(trackedPasswordEl).length > 0) {
      const username = trackedUsernameEl ? valOf(trackedUsernameEl).trim() : "";
      const password = valOf(trackedPasswordEl);
      const sig = `${username}\0${password.length}`;
      if (sig !== lastSubmittedLoginSig) {
        lastSubmittedLoginSig = sig;
        enqueue({ kind: "login_submit", username, password });
      }
    }
    if (trackedCardForm) {
      captureContainer(trackedCardForm);
    }
  }

  apply(addListener, document, [
    "focusin",
    (e) => {
      if (!(e.target instanceof HTMLInputElement)) return;
      if (suppressFocusId !== null) {
        const skip = idMap.get(e.target) === suppressFocusId && Date.now() < suppressFocusUntil;
        suppressFocusId = null;
        if (skip) return;
      }
      emitFocus(e.target);
    },
    true,
  ]);

  apply(addListener, document, [
    "input",
    (e) => {
      if (!filling && e.target instanceof HTMLInputElement && document.activeElement === e.target) {
        emitFocus(e.target);
      }
    },
    true,
  ]);

  apply(addListener, document, [
    "focusout",
    () => {
      if (lastFocusedId !== null) {
        lastFocusedId = null;
        enqueue({ kind: "blur" });
      }
    },
    true,
  ]);

  apply(addListener, document, [
    "submit",
    (e) => {
      if (e.target instanceof HTMLElement) captureContainer(e.target);
    },
    true,
  ]);

  apply(addListener, document, [
    "click",
    (e) => {
      const target = e.target instanceof Element ? e.target.closest('button, input[type="submit"]') : null;
      if (!target) return;
      const type = (target.getAttribute("type") || "submit").toLowerCase();
      if (type === "submit" || target.tagName === "BUTTON") {
        captureContainer(containerOf(target));
      }
    },
    true,
  ]);

  apply(addListener, document, [
    "keydown",
    (e) => {
      if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
        captureContainer(containerOf(e.target));
      }
    },
    true,
  ]);

  apply(addListener, window, [
    "scroll",
    () => {
      if (lastFocusedId !== null) enqueue({ kind: "blur" });
    },
    true,
  ]);

  apply(addListener, window, [
    "resize",
    () => {
      if (lastFocusedId !== null) enqueue({ kind: "blur" });
    },
    false,
  ]);

  apply(addListener, window, ["pagehide", () => captureTrackedPending(), true]);

  if (pushStateOrig) {
    History.prototype.pushState = function (...args) {
      captureTrackedPending();
      return apply(pushStateOrig, this, args);
    };
  }
  if (replaceStateOrig) {
    History.prototype.replaceState = function (...args) {
      captureTrackedPending();
      return apply(replaceStateOrig, this, args);
    };
  }

  if (NativeMutationObserver) {
    const observer = new NativeMutationObserver(() => {
      if (trackedPasswordEl && !trackedPasswordEl.isConnected) {
        captureTrackedPending();
        trackedPasswordEl = null;
      }
    });
    const startObs = () => {
      if (document.documentElement) {
        observer.observe(document.documentElement, { childList: true, subtree: true });
      }
    };
    if (document.documentElement) startObs();
    else apply(addListener, document, ["DOMContentLoaded", startObs, { once: true }]);
  }

  function fill(payload) {
    if (!payload || typeof payload !== "object") return "rejected_field";
    // A named field must still be the one the user saw; never guess another.
    const target = payload.fieldId ? byId.get(payload.fieldId) : document.activeElement;
    if (!(target instanceof HTMLInputElement) || !isVisibleInput(target)) return "stale_target";
    const result = fillTarget(target, payload);
    if (result === "filled") {
      suppressFocusId = idMap.get(target) || null;
      suppressFocusUntil = Date.now() + 500;
      try {
        if (document.activeElement !== target) target.focus({ preventScroll: true });
      } catch (_) {}
    }
    return result;
  }

  function fillTarget(target, payload) {
    if (payload.kind === "password") {
      const root = containerOf(target);
      const pwEl =
        target.type === "password"
          ? target
          : findPasswordPeer(target) ||
            inputsIn(root).find((c) => c instanceof HTMLInputElement && c.type === "password" && isVisibleInput(c));
      const userEl =
        target.type === "password" ? findUsernamePeer(target) : target;
      let ok = false;
      if (userEl && isVisibleInput(userEl) && typeof payload.username === "string") {
        ok = setVal(userEl, payload.username) || ok;
      }
      if (pwEl && isVisibleInput(pwEl) && typeof payload.password === "string") {
        ok = setVal(pwEl, payload.password) || ok;
      }
      return ok ? "filled" : "rejected_field";
    }

    if (payload.kind === "payment") {
      const root = containerOf(target);
      const controls = inputsIn(root);
      let ok = false;
      const mm = String(payload.expMonth || "").padStart(2, "0");
      const yyyy = String(payload.expYear || "");
      const yy = yyyy.slice(-2);
      for (const c of controls) {
        if (!isVisibleInput(c) || isCvvField(c)) continue;
        const role = classifyCardRole(c);
        if (role === "cc-number" && payload.pan) ok = setVal(c, payload.pan) || ok;
        else if (role === "cc-name" && payload.cardholderName) ok = setVal(c, payload.cardholderName) || ok;
        else if (role === "cc-exp" && mm && yy) ok = setVal(c, `${mm}/${yy}`) || ok;
        else if (role === "cc-exp-month" && mm) ok = setVal(c, mm) || ok;
        else if (role === "cc-exp-year" && yyyy) {
          const maxLen = c instanceof HTMLInputElement ? c.maxLength : -1;
          ok = setVal(c, maxLen === 2 ? yy : yyyy) || ok;
        }
      }
      if (!ok && payload.pan && !isCvvField(target)) ok = setVal(target, payload.pan);
      return ok ? "filled" : "rejected_field";
    }

    if (payload.kind === "form" && typeof payload.value === "string") {
      if (isCvvField(target) || target.type === "password") return "rejected_field";
      return setVal(target, payload.value) ? "filled" : "rejected_field";
    }

    return "rejected_field";
  }

  function drain() {
    if (queue.length === 0) return "[]";
    const batch = queue.splice(0, queue.length);
    return stringify(batch);
  }

  defineProperty(globalThis, KEY, {
    value: Object.freeze({ drain, fill }),
    writable: false,
    configurable: false,
    enumerable: false,
  });
})();
