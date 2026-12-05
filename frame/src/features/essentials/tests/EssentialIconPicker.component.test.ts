import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import EssentialIconPicker from "../components/EssentialIconPicker.svelte";

const native = vi.hoisted(() => ({
  setIcon: vi.fn(async () => ({ accepted: true, operation_id: null })),
  holdModal: vi.fn(() => vi.fn()),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsSetTabIcon: native.setIcon });
});
vi.mock("$domain/surface", () => ({ holdChromeModal: native.holdModal }));

afterEach(() => {
  native.setIcon.mockClear();
  native.holdModal.mockClear();
});

test("the picker sends the chosen symbol and closes after native applies it", async () => {
  const onclose = vi.fn();
  const screen = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: null,
    onclose,
  });
  const dialog = screen.getByRole("dialog", { name: "Change icon" });
  await expect.element(dialog).toBeVisible();
  // The page title is context, not a new name for the tile.
  expect(screen.container.textContent).toContain("Work mail");

  const symbol = screen.getByRole("radio", { name: "Symbol 4" });
  await userEvent.click(symbol);
  expect(symbol.element().getAttribute("aria-checked")).toBe("true");

  await userEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(native.setIcon).toHaveBeenCalledExactlyOnceWith("mail", { kind: "symbol", index: 3 });
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
});

test("typing one emoji offers it, and No icon clears the mark", async () => {
  const onclose = vi.fn();
  const screen = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: { kind: "emoji", text: "🚀" },
    onclose,
  });
  const field = screen.getByRole("textbox");
  await userEvent.fill(field, "🎨");
  await userEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(native.setIcon).toHaveBeenCalledExactlyOnceWith("mail", {
    kind: "emoji",
    text: "🎨",
  });
  await expect.poll(() => onclose.mock.calls.length).toBe(1);

  native.setIcon.mockClear();
  onclose.mockClear();
  await screen.unmount();
  const again = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: { kind: "emoji", text: "🚀" },
    onclose,
  });
  await userEvent.click(again.getByRole("radio", { name: "No icon" }));
  await userEvent.click(again.getByRole("button", { name: "Done" }));
  expect(native.setIcon).toHaveBeenCalledExactlyOnceWith("mail", null);
});

test("invalid input cannot submit a stale emoji, and erasing the field selects no icon", async () => {
  const onclose = vi.fn();
  const screen = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: { kind: "emoji", text: "🚀" },
    onclose,
  });
  const field = screen.getByRole("textbox");
  const done = screen.getByRole("button", { name: "Done" });

  await userEvent.fill(field, "not an emoji");
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("Enter one emoji, or choose a symbol.");
  await expect.element(done).toBeDisabled();
  await expect
    .element(screen.getByRole("radio", { name: "No icon" }))
    .toHaveAttribute("aria-checked", "true");
  await userEvent.keyboard("{Enter}");
  expect(native.setIcon).not.toHaveBeenCalled();
  expect(onclose).not.toHaveBeenCalled();

  await userEvent.fill(field, "");
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  await userEvent.click(done);
  expect(native.setIcon).toHaveBeenCalledExactlyOnceWith("mail", null);
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
});

test("a rejected change keeps the selection available for a successful retry", async () => {
  native.setIcon.mockResolvedValueOnce({ accepted: false, operation_id: null });
  const onclose = vi.fn();
  const screen = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: null,
    onclose,
  });
  const symbol = screen.getByRole("radio", { name: "Symbol 4" });
  await userEvent.click(symbol);
  await userEvent.click(screen.getByRole("button", { name: "Done" }));

  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent(
      "The icon change could not be confirmed. Your selection is still here. Try again.",
    );
  await expect.element(screen.getByRole("dialog", { name: "Change icon" })).toBeVisible();
  expect(onclose).not.toHaveBeenCalled();
  expect(symbol.element().getAttribute("aria-checked")).toBe("true");

  await userEvent.click(screen.getByRole("button", { name: "Done" }));
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(native.setIcon).toHaveBeenCalledTimes(2);
  expect(native.setIcon).toHaveBeenLastCalledWith("mail", { kind: "symbol", index: 3 });
});

test("the modal owns initial and trapped focus, Escape closes, and focus returns", async () => {
  const opener = document.createElement("button");
  opener.textContent = "Change icon opener";
  const background = document.createElement("button");
  background.textContent = "Background control";
  document.body.append(opener, background);
  opener.focus();
  const onclose = vi.fn();

  try {
    const screen = await render(EssentialIconPicker, {
      id: "mail",
      title: "Work mail",
      current: null,
      onclose,
    });
    const field = screen.getByRole("textbox");
    const done = screen.getByRole("button", { name: "Done" });
    await expect.element(field).toHaveFocus();

    background.focus();
    expect(document.activeElement).not.toBe(background);
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    await expect.element(done).toHaveFocus();
    await userEvent.keyboard("{Tab}");
    await expect.element(field).toHaveFocus();

    await userEvent.keyboard("{Escape}");
    await expect.poll(() => onclose.mock.calls.length).toBe(1);
    expect(native.setIcon).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(opener);
  } finally {
    opener.remove();
    background.remove();
  }
});

test("Cancel leaves the mark untouched", async () => {
  const onclose = vi.fn();
  const screen = await render(EssentialIconPicker, {
    id: "mail",
    title: "Work mail",
    current: { kind: "emoji", text: "🚀" },
    onclose,
  });
  await userEvent.click(screen.getByRole("radio", { name: "Symbol 2", exact: true }));
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(native.setIcon).not.toHaveBeenCalled();
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
});
