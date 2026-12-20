import { describe, expect, it } from "vitest";

const scripts = import.meta.glob<string>(
  "../../../../../crates/zephium-engine/src/host/autofill_script.js",
  { query: "?raw", import: "default", eager: true },
);
const rawScript = Object.values(scripts)[0] ?? "";

function installAutofillScript(nonce: string) {
  const src = rawScript.replace("__ZEPHIUM_AF_KEY__", nonce);
  new Function(src)();
  return (globalThis as Record<string, unknown>)[nonce] as {
    drain: () => string;
    fill: (payload: Record<string, unknown>) => string;
  };
}

describe("autofill_script.js DOM detection & React-compatible fill", () => {
  it("captures login submit, ignores CVV on card submit, captures general form answers, and dispatches input/change on fill", () => {
    const nonce = "__zephium_af_test_unit_1__";
    const api = installAutofillScript(nonce);

    // 1. Login form
    const loginForm = document.createElement("form");
    const userInput = document.createElement("input");
    userInput.type = "email";
    userInput.name = "email";
    userInput.value = "alice@example.com";
    const passInput = document.createElement("input");
    passInput.type = "password";
    passInput.name = "password";
    passInput.value = "S3cretLogin!";
    loginForm.append(userInput, passInput);
    document.body.append(loginForm);

    loginForm.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    const loginEvents = JSON.parse(api.drain()) as Array<Record<string, unknown>>;
    expect(loginEvents).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          kind: "login_submit",
          username: "alice@example.com",
          password: "S3cretLogin!",
        }),
      ]),
    );

    // 2. Payment card form with CVV field (CVV MUST be ignored!)
    const cardForm = document.createElement("form");
    const nameInput = document.createElement("input");
    nameInput.autocomplete = "cc-name";
    nameInput.value = "Alice Example";
    const panInput = document.createElement("input");
    panInput.autocomplete = "cc-number";
    panInput.value = "4242 4242 4242 4242";
    const expInput = document.createElement("input");
    expInput.autocomplete = "cc-exp";
    expInput.value = "12/29";
    const cvvInput = document.createElement("input");
    cvvInput.autocomplete = "cc-csc";
    cvvInput.name = "cvv";
    cvvInput.value = "987";
    cardForm.append(nameInput, panInput, expInput, cvvInput);
    document.body.append(cardForm);

    cardForm.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    const cardEvents = JSON.parse(api.drain()) as Array<Record<string, unknown>>;
    const cardEvt = cardEvents.find((e) => e.kind === "card_submit");
    expect(cardEvt).toMatchObject({
      kind: "card_submit",
      cardholderName: "Alice Example",
      pan: "4242424242424242",
      expMonth: 12,
      expYear: 2029,
    });
    expect(JSON.stringify(cardEvents)).not.toContain("987");

    // 3. Controlled React-style input receives native setter + bubbling input & change events on fill
    let sawInput = false;
    let sawInputEvent = false;
    let sawChange = false;
    userInput.value = "";
    passInput.value = "";
    userInput.addEventListener("input", (event) => {
      sawInput = true;
      sawInputEvent = event instanceof InputEvent && event.inputType === "insertReplacementText";
    });
    passInput.addEventListener("change", () => {
      sawChange = true;
    });
    userInput.focus();
    api.drain(); // the user's own focus is fine; only the host fill must stay quiet
    const filled = api.fill({
      kind: "password",
      username: "filled@example.com",
      password: "NewFilledPass!42",
    });
    expect(filled).toBe("filled");
    expect(sawInputEvent).toBe(true);
    // The host fill must not make the page script re-offer suggestions.
    expect(api.drain()).not.toContain('"kind":"focus"');
    expect(userInput.value).toBe("filled@example.com");
    expect(passInput.value).toBe("NewFilledPass!42");
    expect(sawInput).toBe(true);
    expect(sawChange).toBe(true);

    loginForm.remove();
    cardForm.remove();
  });

  it("reports a typed outcome and never fills CVV, stale, or password-as-form targets", () => {
    const api = installAutofillScript("__zephium_af_test_unit_2__");
    const form = document.createElement("form");
    const email = document.createElement("input");
    email.type = "email";
    email.name = "contact_email";
    const cvv = document.createElement("input");
    cvv.name = "cvv";
    cvv.autocomplete = "cc-csc";
    form.append(email, cvv);
    document.body.append(form);

    email.focus();
    const events = JSON.parse(api.drain()) as Array<Record<string, unknown>>;
    const focus = events.find((e) => e.kind === "focus");
    expect(focus).toMatchObject({ category: "form" });
    const fieldId = String(focus?.fieldId);

    // General form answer fills the exact tracked field even after blur.
    cvv.focus();
    expect(api.fill({ kind: "form", fieldId, value: "me@example.test" })).toBe("filled");
    expect(email.value).toBe("me@example.test");

    // A card payload aimed at a CVV field is refused and writes nothing.
    cvv.focus();
    expect(api.fill({ kind: "payment", pan: "4242424242424242" })).toBe("rejected_field");
    expect(cvv.value).toBe("");

    // Unknown field ids are stale: never fall back to the active element.
    expect(api.fill({ kind: "form", fieldId: "f9999", value: "x" })).toBe("stale_target");
    expect(cvv.value).toBe("");

    // A detached field is stale.
    email.remove();
    expect(api.fill({ kind: "form", fieldId, value: "y" })).toBe("stale_target");
    form.remove();
  });
});
