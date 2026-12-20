import { beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { nativeEventNames } from "$shared/ipc/native-events";

const native = vi.hoisted(() => ({
  airspaceCuts: vi.fn().mockResolvedValue(true),
  autofillPromptAccept: vi.fn().mockResolvedValue(true),
  autofillPromptDismiss: vi.fn().mockResolvedValue(true),
  autofillPromptReopen: vi.fn().mockResolvedValue(true),
  autofillPromptNever: vi.fn().mockResolvedValue(true),
  autofillSuggestionPick: vi.fn().mockResolvedValue("filled"),
  autofillSuggestionsDismiss: vi.fn().mockResolvedValue(true),
}));

vi.mock("$shared/ipc/bindings", () => ({
  commands: native,
}));

import { autofill, AutofillSavePopover, AutofillSuggestionDropdown } from "../index";

beforeEach(() => {
  vi.clearAllMocks();
  native.autofillSuggestionPick.mockResolvedValue("filled");
  autofill.init();
});

function showSuggestions(generation: number, items: Array<Record<string, string>>) {
  window.dispatchEvent(
    new CustomEvent(nativeEventNames.autofillSuggestionsChanged, {
      detail: {
        suggestions: {
          generation,
          rect: { x: 120, y: 200, width: 280, height: 32 },
          items,
        },
      },
    }),
  );
}

const EMAIL_ITEM = {
  id: "form-1",
  kind: "form",
  primary: "me@example.test",
  secondary: "email",
};

describe("Autofill non-blocking popups", () => {
  it("renders Save password & Save card popovers without inert and supports Escape + Never", async () => {
    const screen = await render(AutofillSavePopover);

    window.dispatchEvent(
      new CustomEvent(nativeEventNames.autofillPromptChanged, {
        detail: {
          prompt: {
            kind: "save_card",
            origin: "https://shop.example",
            host: "shop.example",
            visible: true,
            username: "",
            password_length: 0,
            card_brand: "Visa",
            card_last4: "4242",
            cardholder_name: "Alice",
            exp_month: 12,
            exp_year: 2029,
            nickname: "",
          },
          indicator: "payment",
        },
      }),
    );

    await expect.element(screen.getByText(/Save card ending in •••• 4242/i)).toBeVisible();
    await expect.element(screen.getByText(/Security code \(CVV\) is never saved/i)).toBeVisible();
    // Non-blocking: document body must never be locked with inert.
    expect(document.body.hasAttribute("inert")).toBe(false);

    await screen.getByRole("button", { name: /Never for this site/i }).click();
    expect(native.autofillPromptNever).toHaveBeenCalledTimes(1);

    // Password prompt + Escape dismiss
    window.dispatchEvent(
      new CustomEvent(nativeEventNames.autofillPromptChanged, {
        detail: {
          prompt: {
            kind: "save_password",
            origin: "https://github.com",
            host: "github.com",
            visible: true,
            username: "alice",
            password_length: 14,
            card_brand: "",
            card_last4: "",
            cardholder_name: "",
            exp_month: 0,
            exp_year: 0,
            nickname: "",
          },
          indicator: "password",
        },
      }),
    );

    await expect.element(screen.getByText(/Save password for github.com/i)).toBeVisible();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(native.autofillPromptDismiss).toHaveBeenCalledTimes(1);
  });

  it("navigates AutofillSuggestionDropdown with ArrowDown/Enter and Escape", async () => {
    const screen = await render(AutofillSuggestionDropdown);

    window.dispatchEvent(
      new CustomEvent(nativeEventNames.autofillSuggestionsChanged, {
        detail: {
          suggestions: {
            generation: 11,
            rect: { x: 120, y: 200, width: 280, height: 32 },
            items: [
              {
                id: "login-1",
                kind: "password",
                primary: "alice@example.com",
                secondary: "example.com",
              },
              {
                id: "login-2",
                kind: "password",
                primary: "bob@example.com",
                secondary: "example.com",
              },
            ],
          },
        },
      }),
    );

    await expect.element(screen.getByText("alice@example.com")).toBeVisible();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(native.autofillSuggestionPick).toHaveBeenCalledWith("login-2", 11);
  });

  it("fills once for pointerdown plus click and closes only after the native result", async () => {
    let settle: (value: string) => void = () => {};
    native.autofillSuggestionPick.mockReturnValueOnce(
      new Promise<string>((resolve) => {
        settle = resolve;
      }),
    );
    const screen = await render(AutofillSuggestionDropdown);
    showSuggestions(21, [EMAIL_ITEM]);

    const row = screen.getByRole("option", { name: /me@example.test/ });
    await expect.element(row).toBeVisible();
    await row.click();
    await row.click();
    expect(native.autofillSuggestionPick).toHaveBeenCalledTimes(1);
    expect(native.autofillSuggestionPick).toHaveBeenCalledWith("form-1", 21);

    // Still on screen while the page has not answered.
    await expect.element(screen.getByText("me@example.test")).toBeVisible();
    settle("filled");
    await vi.waitFor(() => expect(autofill.suggestions()).toBeNull());
  });

  it("keeps the list and shows an alert when the fill fails, then lets the user retry", async () => {
    native.autofillSuggestionPick.mockResolvedValueOnce("failed");
    const screen = await render(AutofillSuggestionDropdown);
    showSuggestions(31, [EMAIL_ITEM]);

    await screen.getByRole("option", { name: /me@example.test/ }).click();
    await expect.element(screen.getByRole("alert")).toHaveTextContent(/couldn't fill/i);
    expect(autofill.suggestions()).not.toBeNull();

    await screen.getByRole("option", { name: /me@example.test/ }).click();
    expect(native.autofillSuggestionPick).toHaveBeenCalledTimes(2);
    await vi.waitFor(() => expect(autofill.suggestions()).toBeNull());
  });

  it("closes a stale list with a notice and treats a rejected invoke as a failure", async () => {
    native.autofillSuggestionPick.mockResolvedValueOnce("stale");
    const screen = await render(AutofillSuggestionDropdown);
    showSuggestions(41, [EMAIL_ITEM]);
    await screen.getByRole("option", { name: /me@example.test/ }).click();
    await vi.waitFor(() => expect(autofill.suggestions()).toBeNull());
    await expect.element(screen.getByRole("alert")).toHaveTextContent(/page changed/i);

    native.autofillSuggestionPick.mockRejectedValueOnce(new Error("ipc down"));
    showSuggestions(42, [EMAIL_ITEM]);
    await screen.getByRole("option", { name: /me@example.test/ }).click();
    await expect.element(screen.getByRole("alert")).toHaveTextContent(/couldn't fill/i);
    expect(autofill.suggestions()).not.toBeNull();
  });

  it("tells a refused field apart from a technical failure", async () => {
    native.autofillSuggestionPick.mockResolvedValueOnce("rejected");
    const screen = await render(AutofillSuggestionDropdown);
    showSuggestions(43, [EMAIL_ITEM]);
    await screen.getByRole("option", { name: /me@example.test/ }).click();
    const alert = screen.getByRole("alert");
    await expect.element(alert).toHaveTextContent(/can't be filled automatically/i);
    await expect.element(alert).not.toHaveTextContent(/couldn't fill|page changed/i);
    expect(autofill.suggestions()).not.toBeNull();
  });

  it("labels email, password and card suggestions without exposing card numbers", async () => {
    const screen = await render(AutofillSuggestionDropdown);
    showSuggestions(51, [
      EMAIL_ITEM,
      { id: "login-1", kind: "password", primary: "alice", secondary: "example.com" },
      { id: "card-1", kind: "payment", primary: "Visa •••• 4242", secondary: "Alice · Exp 12/29" },
      { id: "addr-1", kind: "form", primary: "1 Main St", secondary: "address-line1" },
    ]);
    await expect.element(screen.getByText("Email")).toBeVisible();
    await expect.element(screen.getByText("Password")).toBeVisible();
    await expect.element(screen.getByText("Card")).toBeVisible();
    await expect.element(screen.getByText("Visa •••• 4242")).toBeVisible();
  });
});
