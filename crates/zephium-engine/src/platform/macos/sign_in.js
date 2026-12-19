(() => {
  // Notes what a person typed to sign in, so it can be kept if they say so,
  // and fills in what they kept when they ask. It runs in a world the page
  // cannot reach, and does nothing until a password field takes focus.
  const CHECKS = 24;
  const PAUSE = 500;
  const tell = (what) => webkit.messageHandlers.zephiumSignIn.postMessage(what);
  const typed = new Set(["text", "email", "tel", "url", ""]);
  let field = null;
  let timer = 0;

  const shown = (input) =>
    input.isConnected &&
    !input.disabled &&
    input.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const around = (input) => input.form ?? input.getRootNode();
  const inputs = (input) =>
    [...around(input).querySelectorAll("input")].slice(0, 200);
  const purpose = (input) => input.autocomplete.toLowerCase();

  const nameOf = (password) => {
    const all = inputs(password);
    const said = all.find((i) => /\busername\b/.test(purpose(i)));
    if (said) return said;
    const before = all
      .slice(0, all.indexOf(password))
      .filter((i) => typed.has(i.type) && !/one-time-code/.test(purpose(i)));
    return (
      before.findLast((i) => i.type === "email") ??
      before.findLast(shown) ??
      null
    );
  };
  const passwordOf = (near) => {
    const all = inputs(near).filter((i) => i.type === "password" && i.value);
    if (all.length < 2) return all[0] ?? null;
    // Changing one: the new password is what will sign in next time.
    const said = all.find((i) => /\bnew-password\b/.test(purpose(i)));
    if (said) return said;
    const [last, before] = [all.at(-1), all.at(-2)];
    return last.value === before.value ? last : all[0];
  };

  const gone = () => {
    clearInterval(timer);
    let left = CHECKS;
    const watched = field;
    timer = setInterval(() => {
      if (!watched || !shown(watched)) tell(["gone"]);
      else if (--left > 0) return;
      clearInterval(timer);
    }, PAUSE);
  };
  const take = () => {
    if (!field || !field.isConnected) return;
    const password = passwordOf(field);
    if (!password) return;
    tell(["sent", nameOf(password)?.value ?? "", password.value]);
    gone();
  };

  const listen = () => {
    addEventListener("submit", (e) => e.isTrusted && take(), true);
    addEventListener(
      "keydown",
      (e) => {
        const at = e.composedPath()[0];
        if (e.isTrusted && e.key === "Enter" && at instanceof HTMLInputElement) take();
      },
      true,
    );
    addEventListener(
      "click",
      (e) => {
        const pressed = e.composedPath().find(
          (at) =>
            at instanceof Element &&
            at.matches("button, [role=button], input[type=submit], input[type=button], a"),
        );
        if (e.isTrusted && pressed) take();
      },
      true,
    );
  };
  addEventListener(
    "focusin",
    (e) => {
      const at = e.composedPath()[0];
      if (!(at instanceof HTMLInputElement) || at.type !== "password") return;
      if (!field) listen();
      field = at;
    },
    true,
  );

  const write = (input, value) => {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const focused = () => {
    let at = document.activeElement;
    while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
    return at instanceof HTMLInputElement ? at : null;
  };
  const passwords = () =>
    [...document.querySelectorAll('input[type="password"]')].slice(0, 50).filter(shown);

  globalThis.__zephiumSignIn = Object.freeze({
    stays: () => passwords().length > 0,
    // The site is compared here too, in the very document it would fill.
    fill: (site, name, password) => {
      if (location.origin !== site) return false;
      const at = focused();
      const near = at && shown(at) ? at : null;
      const open = near
        ? inputs(near).filter((i) => i.type === "password" && shown(i))
        : passwords();
      const target =
        near?.type === "password"
          ? near
          : (open.find((i) => !/\bnew-password\b/.test(purpose(i))) ?? null);
      const named = target ? nameOf(target) : near;
      if (!target && !(named && typed.has(named.type))) return false;
      if (named && name && shown(named) && !named.readOnly) write(named, name);
      if (target) {
        write(target, password);
        if (!field) listen();
        field = target;
        target.focus();
      }
      return true;
    },
  });
})();
