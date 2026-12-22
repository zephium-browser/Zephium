// Presses one button that plainly rejects cookies, in any frame, for this test
// only. Labels are matched whole, so nothing that accepts, saves a choice or
// offers payment can be pressed. Runs apart from the page's own scripts.
(() => {
  if (!location.hostname && location.protocol !== 'about:') return;
  const labels = new Set([
    'reject', 'reject all', 'reject all cookies', 'reject cookies', 'reject additional cookies',
    'reject non-essential cookies', 'reject non essential cookies', 'reject optional cookies',
    'reject all non-required', 'reject all optional cookies', 'reject all non-essential cookies',
    'decline', 'decline all', 'decline all cookies', 'refuse all', 'i do not agree', 'do not agree',
    'i disagree', 'disagree', 'disagree and close', 'continue without accepting',
    'continue without agreeing', 'i reject all', 'reject all (except strictly necessary',
    'i reject all (except strictly necessary', 'essential cookies only', 'only essential cookies',
    'necessary cookies only', 'only necessary cookies', 'essential only', 'do not consent',
    'reject non-essential',
    'odrzuć', 'odrzuć wszystko', 'odrzuć wszystkie', 'nie zgadzam się', 'nie wyrażam zgody',
    'ablehnen', 'alle ablehnen', 'alles ablehnen', 'nicht zustimmen',
    'refuser', 'tout refuser', 'refuser tout', 'je refuse', 'continuer sans accepter',
    'rechazar', 'rechazar todo', 'rechazar todas', 'rechazarlas todas', 'rechazar y cerrar',
    'no acepto', 'continuar sin aceptar',
  ]);
  // A page served to ask for consent is itself the notice.
  const consentPage = location.hostname.startsWith('consent.');
  const about = /cookie|consent|privacy|ciastecz|zgod|prywatn|datenschutz|einwilligung|données|confidentialité|traceurs|privacidad|consentimiento/i;
  const marked = /cookie|consent|cmp|didomi|onetrust|gdpr|privacy|truste|usercentrics|qc-|sp_message|fc-/i;
  const clean = s => s.toLowerCase().replace(/\s+/g, ' ').replace(/^[^\p{L}]+|[^\p{L}]+$/gu, '');
  const parent = e => e.parentElement || e.getRootNode()?.host || null;
  // The button has to sit in something that is a consent notice.
  function inNotice(button) {
    for (let e = parent(button), n = 0; e && n < 20; e = parent(e), n++) {
      const root = e === document.body || e === document.documentElement;
      if (root && window === top && !consentPage) return false;
      const name = e.id + ' ' + (typeof e.className === 'string' ? e.className : '') + ' ' + e.tagName;
      const notice = root || marked.test(name) || /dialog/i.test(e.getAttribute('role') || '') ||
        e.tagName === 'DIALOG' || getComputedStyle(e).position === 'fixed';
      if (notice && about.test((e.textContent || '') + (e.shadowRoot?.textContent || ''))) return true;
    }
    return false;
  }
  function* roots(root, depth) {
    yield root;
    if (depth > 3) return;
    for (const e of root.querySelectorAll('*'))
      if (e.shadowRoot) yield* roots(e.shadowRoot, depth + 1);
  }
  function plain(button) {
    const text = clean(button.innerText || button.value || button.textContent || '');
    if (!labels.has(text) || button.disabled) return null;
    // A link that leads somewhere is not an answer to the notice.
    const href = button.tagName === 'A' ? button.getAttribute('href') : null;
    if (href && !href.startsWith('#') && !href.startsWith('javascript:')) return null;
    const box = button.getBoundingClientRect();
    if (box.width < 2 || box.height < 2 || getComputedStyle(button).visibility !== 'visible') return null;
    return inNotice(button) ? text : null;
  }
  let tries = 0;
  const timer = setInterval(() => {
    if (++tries > 30) return clearInterval(timer);
    if (!document.body) return;
    for (const root of roots(document, 0)) {
      for (const button of root.querySelectorAll('button,[role="button"],a,input[type="button"],input[type="submit"]')) {
        const text = plain(button);
        if (!text) continue;
        clearInterval(timer);
        button.click();
        window.__labRejected = text;
        window.webkit?.messageHandlers?.labConsent?.postMessage(text)?.catch(() => {});
        return;
      }
    }
  }, 500);
})();
