import "$styles/global.css";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import SegmentedControl from "../SegmentedControl.svelte";

// The shape Settings → Sites renders: a sensitive origin cannot be always allowed.
const options = [
  { value: "always", label: "Always", disabled: true },
  { value: "ask", label: "Ask" },
  { value: "never", label: "Never" },
];

test("the arrows wrap past a disabled segment instead of stopping on it", async () => {
  const screen = await render(SegmentedControl, { label: "Access", options, value: "ask" });
  const ask = screen.getByRole("radio", { name: "Ask" });
  const never = screen.getByRole("radio", { name: "Never" });
  await ask.click();
  await expect.element(ask).toHaveFocus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.element(never).toHaveFocus();
  await userEvent.keyboard("{ArrowRight}");
  await expect.element(ask).toHaveFocus();
});

test("Home and End land on the ends that can take focus", async () => {
  const screen = await render(SegmentedControl, { label: "Access", options, value: "ask" });
  const ask = screen.getByRole("radio", { name: "Ask" });
  const never = screen.getByRole("radio", { name: "Never" });
  await ask.click();
  await userEvent.keyboard("{End}");
  await expect.element(never).toHaveFocus();
  await userEvent.keyboard("{Home}");
  await expect.element(ask).toHaveFocus();
});

test("the group's tab stop is the first segment that can take focus", async () => {
  const screen = await render(SegmentedControl, { label: "Access", options, value: "" });
  await userEvent.keyboard("{Tab}");
  await expect.element(screen.getByRole("radio", { name: "Ask" })).toHaveFocus();
});
