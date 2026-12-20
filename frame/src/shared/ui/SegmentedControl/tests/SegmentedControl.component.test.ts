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

test("a right-to-left group mirrors only the sideways arrows", async () => {
  const previous = document.documentElement.getAttribute("dir");
  document.documentElement.dir = "rtl";
  try {
    const screen = await render(SegmentedControl, {
      label: "Access",
      options: [
        { value: "one", label: "One" },
        { value: "two", label: "Two" },
        { value: "three", label: "Three" },
      ],
      value: "two",
    });
    const two = screen.getByRole("radio", { name: "Two" });
    const three = screen.getByRole("radio", { name: "Three" });
    await two.click();
    await userEvent.keyboard("{ArrowDown}");
    await expect.element(three).toHaveFocus();
    await userEvent.keyboard("{ArrowUp}");
    await expect.element(two).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    await expect.element(three).toHaveFocus();
  } finally {
    if (previous === null) document.documentElement.removeAttribute("dir");
    else document.documentElement.setAttribute("dir", previous);
  }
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

test("the in-app reduce-motion switch stills the travelling thumb", async () => {
  const screen = await render(SegmentedControl, {
    label: "Theme",
    options: [
      { value: "light", label: "Light" },
      { value: "dark", label: "Dark" },
    ],
    value: "light",
  });
  const thumb = screen.container.querySelector(".thumb");
  if (!(thumb instanceof HTMLElement)) throw new Error("the control draws its thumb");
  expect(getComputedStyle(thumb).transitionProperty).not.toBe("none");
  const previous = document.documentElement.dataset.reduceMotion;
  try {
    document.documentElement.dataset.reduceMotion = "true";
    expect(getComputedStyle(thumb).transitionProperty).toBe("none");
  } finally {
    if (previous === undefined) delete document.documentElement.dataset.reduceMotion;
    else document.documentElement.dataset.reduceMotion = previous;
  }
});
