(() => {
  const place = () => Math.max(0, Math.round(window.scrollY || 0));
  try {
    const width = window.innerWidth;
    const height = window.innerHeight;
    const view = width * height;
    if (!view || !document.body) return null;
    const seen = (node) => {
      const style = getComputedStyle(node);
      if (style.display === "none" || style.visibility === "hidden" || Number(style.opacity) < 0.05)
        return 0;
      const box = node.getBoundingClientRect();
      const across = Math.min(box.right, width) - Math.max(box.left, 0);
      const down = Math.min(box.bottom, height) - Math.max(box.top, 0);
      return across > 0 && down > 0 ? across * down : 0;
    };
    // Nothing is shown of a page while a secret is written in it, whether it
    // shows as dots or not. A form of another site can't be asked.
    const secret =
      'input[type="password"],input[autocomplete*="password" i],input[autocomplete="one-time-code"],input[autocomplete^="cc-" i]';
    const roots = [document];
    for (let at = 0, looked = 0; at < roots.length && looked < 4000; at++) {
      for (const input of roots[at].querySelectorAll(secret)) if (input.value) return -1;
      for (const node of roots[at].querySelectorAll("*")) {
        if (++looked > 4000) break;
        if (node.shadowRoot) roots.push(node.shadowRoot);
      }
    }
    const known = [
      "#onetrust-banner-sdk",
      "#onetrust-pc-sdk",
      "#CybotCookiebotDialog",
      "#usercentrics-root",
      "#didomi-notice",
      "#didomi-popup",
      ".qc-cmp2-container",
      "#truste-consent-track",
      "#consent_blackbar",
      ".truste_overlay",
      ".truste_box_overlay",
      '[id^="sp_message_container"]',
      ".fc-consent-root",
      "#cmpbox",
      "#iubenda-cs-banner",
      ".osano-cm-window",
      "#cookie-law-info-bar",
      "#CookieConsent",
      ".cc-window",
      "#ketch-banner",
      "#termly-code-snippet-support",
      'iframe[src*="consent"]',
      'iframe[title*="consent" i]',
      'iframe[title*="cookie" i]',
      "form#captcha-form",
      "#challenge-form",
      ".cf-turnstile",
      'iframe[src*="/recaptcha/api2/bframe"]',
      'iframe[src*="hcaptcha.com/captcha"]',
      'iframe[src*="login" i]',
      'iframe[src*="signin" i]',
      'iframe[src*="/auth" i]',
    ].join(",");
    for (const node of document.querySelectorAll(known)) if (seen(node) > view * 0.02) return -1;
    const words =
      /cookie|consent|gdpr|datenschutz|ciastecz|zgod[ay]|accept all|reject all|alle akzeptieren|tout accepter|aceptar todo|accetta tutto|verify (?:you are|you're) human|captcha/i;
    const modal = 'dialog[open],[role="dialog"],[role="alertdialog"],[aria-modal="true"]';
    const pinned = (node) => {
      for (let at = node, up = 0; at && at !== document.body && up < 4; at = at.parentElement, up++) {
        const position = getComputedStyle(at).position;
        if (position === "fixed" || position === "sticky") return true;
      }
      return false;
    };
    let looked = 0;
    for (const node of document.querySelectorAll(`${modal},body > *,body > * > *`)) {
      if (++looked > 600) break;
      const area = seen(node);
      if (area < view * 0.04) continue;
      const dialog = node.matches(modal);
      if (!dialog && !pinned(node)) continue;
      if (words.test((node.innerText || "").slice(0, 1500))) return -1;
      if (dialog && area > view * 0.25) return -1;
    }
    // What floats over the middle or the foot of the page is seldom the page.
    // Bars along the top and columns at a side belong to it.
    const main = document.querySelector("main,article,[role=main],h1");
    const floats = new Set();
    for (let across = 1; across < 8; across++) {
      for (let down = 1; down < 8; down++) {
        const top = document.elementFromPoint((width * across) / 8, (height * down) / 8);
        for (let at = top; at && at !== document.body; at = at.parentElement) {
          if (getComputedStyle(at).position === "fixed") floats.add(at);
        }
      }
    }
    for (const node of floats) {
      const box = node.getBoundingClientRect();
      const column = box.width < width * 0.35 && box.height > height * 0.6;
      const bar = box.top <= 1 && box.height < height * 0.3;
      const page = box.width >= width * 0.95 && box.height >= height * 0.95 && node.contains(main);
      if (!column && !bar && !page && seen(node) > view * 0.05) return -1;
    }
    return place();
  } catch {
    return null;
  }
})()
