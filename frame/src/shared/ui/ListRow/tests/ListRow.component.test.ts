import { expect, test, vi } from "vitest";
import { createRawSnippet } from "svelte";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import ListRow from "../ListRow.svelte";

test("a compact row is 28px, names itself by its label and hands its click on", async () => {
  const onclick = vi.fn();
  const screen = await render(ListRow, {
    label: "Pricing",
    size: "compact",
    tabindex: -1,
    onclick,
    trailing: createRawSnippet(() => ({ render: () => "<span>example.com</span>" })),
  });
  const row = screen.getByRole("button", { name: /Pricing/ }).element() as HTMLButtonElement;
  expect(row.getBoundingClientRect().height).toBe(28);
  expect(row.tabIndex).toBe(-1);
  expect(row.hasAttribute("aria-pressed")).toBe(false);
  row.dispatchEvent(new MouseEvent("click", { bubbles: true, metaKey: true }));
  expect(onclick.mock.calls[0]![0]).toBeInstanceOf(MouseEvent);
  expect((onclick.mock.calls[0]![0] as MouseEvent).metaKey).toBe(true);
});

test("a choice row says whether it is chosen", async () => {
  const screen = await render(ListRow, { label: "Dark", selected: false });
  expect(screen.getByRole("button", { name: "Dark" }).element().getAttribute("aria-pressed")).toBe(
    "false",
  );
});
