import { expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { tabFixture, revision } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import { events } from "$shared/ipc/native-events";
import TabRow from "../components/TabRow.svelte";

test("presentation sentinels expose the exact title and revision synchronously", async () => {
  const tab = tabFixture({ title: "  <img onerror=unsafe()> & title  " });
  const screen = await render(TabRow, {
    tab,
    active: true,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  const row = screen.container.querySelector("[data-zephium-tab-id]")!;
  expect(row.getAttribute("data-zephium-tab-id")).toBe(tab.id);
  expect(row.getAttribute("data-zephium-tab-url")).toBe(tab.url);
  expect(row.getAttribute("data-zephium-projection-revision")).toBe(tab.projection_revision);
  const label = row.querySelector("[data-zephium-tab-label]")!;
  expect(label.textContent).toBe(tab.title);
  expect(label.childElementCount).toBe(0);
  // Validate the production scoped transport, including synchronous delivery.
  const received = vi.fn();
  const stop = await events.presentationTab.listen(received);
  const next = {
    tab: { ...tab, title: "Changed", projection_revision: revision(2) },
    active: tab.id,
  };
  flushSync(() => emitNativeEvent("presentationTab", next));
  expect(received).toHaveBeenCalledExactlyOnceWith({ payload: next });
  stop();
  emitNativeEvent("presentationTab", next);
  expect(received).toHaveBeenCalledTimes(1);
});

test("close buttons show on hover by default and on every row when chosen", async () => {
  const host = document.createElement("div");
  document.body.append(host);
  await render(TabRow, {
    target: host,
    props: {
      tab: tabFixture(),
      active: false,
      splitCandidate: false,
      onSelect: vi.fn(),
      onClose: vi.fn(),
      onContextMenu: vi.fn(),
      onPointerDown: vi.fn(),
      onPointerMove: vi.fn(),
      onPointerUp: vi.fn(),
      onPointerCancel: vi.fn(),
    },
  });
  const close = host.querySelector<HTMLElement>(".tab-close")!;
  const shown = () => getComputedStyle(close).opacity;
  await expect.poll(shown).toBe("0");
  host.dataset.closeButtons = "always";
  await expect.poll(shown).toBe("1");
  host.remove();
});

function renderRow(closable: boolean) {
  const tab = tabFixture({ title: "Docs" });
  const props = {
    tab,
    active: false,
    closable,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  };
  return { tab, props, screen: render(TabRow, props) };
}

test("a middle-click closes a row that has a close button, and only that", async () => {
  const { tab, props, screen } = renderRow(true);
  const row = (await screen).getByRole("button", { name: "Docs", exact: true });
  await userEvent.click(row, { button: "middle" });
  expect(props.onClose).toHaveBeenCalledExactlyOnceWith(tab.id);
  expect(props.onSelect).not.toHaveBeenCalled();
  await userEvent.click(row, { button: "right" });
  expect(props.onClose).toHaveBeenCalledTimes(1);
});

test("a middle press does not start autoscroll", async () => {
  const { screen } = renderRow(true);
  const row = (await screen).getByRole("button", { name: "Docs", exact: true }).element();
  const press = (button: number) => {
    const event = new MouseEvent("mousedown", { button, bubbles: true, cancelable: true });
    row.dispatchEvent(event);
    return event.defaultPrevented;
  };
  expect(press(1)).toBe(true);
  expect(press(0)).toBe(false);
});

test("a middle-click leaves a pinned row open", async () => {
  const { props, screen } = renderRow(false);
  await userEvent.click((await screen).getByRole("button", { name: "Docs", exact: true }), {
    button: "middle",
  });
  expect(props.onClose).not.toHaveBeenCalled();
});

test("a split pane shows only a compact icon glyph with its slot and focus state", async () => {
  const focused = tabFixture({
    title: "Docs",
    split_group_id: "split:a:b",
    split_index: 0,
    split_count: 2,
    is_split_focused: true,
  });
  const screen = await render(TabRow, {
    tab: focused,
    active: true,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  const row = screen.container.querySelector("[data-zephium-tab-id]")!;
  const glyph = row.querySelector<HTMLElement>(".tab-split")!;
  expect(glyph).not.toBeNull();
  expect(glyph.getAttribute("aria-label")).toBe("Split view (1 of 2)");
  expect(glyph.getAttribute("title")).toBe("Split view (1 of 2)");
  expect(glyph.textContent?.trim()).toBe("");
  expect(glyph.getAttribute("data-split-focused")).toBe("true");
  expect(glyph.getAttribute("data-split-index")).toBe("0");
  expect(glyph.getAttribute("data-split-count")).toBe("2");
  expect(glyph.querySelectorAll(".tab-split-cell").length).toBe(2);
  expect(glyph.querySelectorAll(".tab-split-cell")[0]!.getAttribute("data-active")).toBe("true");
  expect(glyph.querySelectorAll(".tab-split-cell")[1]!.getAttribute("data-active")).toBe("false");
  // The row still exposes its own title label alongside the glyph.
  expect(row.querySelector("[data-zephium-tab-label]")?.textContent).toBe("Docs");
  screen.unmount();

  const sibling = tabFixture({
    title: "Notes",
    split_group_id: "split:a:b:c",
    split_index: 1,
    split_count: 3,
    is_split_focused: false,
  });
  const other = await render(TabRow, {
    tab: sibling,
    active: false,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  const otherRow = other.container.querySelector("[data-zephium-tab-id]")!;
  const three = otherRow.querySelector<HTMLElement>(".tab-split")!;
  expect(three.getAttribute("aria-label")).toBe("Split view (2 of 3)");
  expect(three.getAttribute("data-split-focused")).toBe("false");
  expect(otherRow.getAttribute("data-split-sibling")).toBe("true");
  expect(three.querySelectorAll(".tab-split-cell").length).toBe(3);
  expect(three.querySelectorAll(".tab-split-cell")[1]!.getAttribute("data-active")).toBe("true");
  other.unmount();
});

test("a split cell shares one trailing slot between its glyph and close control", async () => {
  const tab = tabFixture({
    title: "Docs",
    split_group_id: "split:a:b",
    split_index: 0,
    split_count: 2,
    is_split_focused: true,
  });
  const onClose = vi.fn();
  const host = document.createElement("div");
  host.style.cssText = "width:56px";
  document.body.append(host);
  const screen = await render(TabRow, {
    target: host,
    props: {
      tab,
      active: true,
      grouped: true,
      splitCandidate: false,
      onSelect: vi.fn(),
      onClose,
      onContextMenu: vi.fn(),
      onPointerDown: vi.fn(),
      onPointerMove: vi.fn(),
      onPointerUp: vi.fn(),
      onPointerCancel: vi.fn(),
    },
  });
  const row = host.querySelector<HTMLElement>("[data-zephium-tab-id]")!;
  expect(row.dataset.split).toBe("2");
  const open = row.querySelector<HTMLElement>(".tab-open")!;
  const glyph = row.querySelector<HTMLElement>(".tab-split")!;
  const close = row.querySelector<HTMLElement>(".tab-close")!;
  const label = row.querySelector<HTMLElement>(".tab-label")!;
  expect(getComputedStyle(label).display).toBe("none");
  expect(getComputedStyle(open).gap).toBe("0px");
  expect(getComputedStyle(open).paddingInlineEnd).toBe("22px");

  const glyphRect = glyph.getBoundingClientRect();
  const closeRect = close.getBoundingClientRect();
  expect(glyphRect.width).toBeGreaterThan(0);
  expect(Math.abs(glyphRect.left - closeRect.left)).toBeLessThanOrEqual(0.5);
  expect(Math.abs(glyphRect.right - closeRect.right)).toBeLessThanOrEqual(0.5);
  expect(
    Math.abs(glyphRect.top + glyphRect.height / 2 - (closeRect.top + closeRect.height / 2)),
  ).toBeLessThanOrEqual(0.5);
  const favicon = row.querySelector<HTMLElement>(".favicon")!;
  expect(favicon.getBoundingClientRect().right).toBeLessThanOrEqual(glyphRect.left);
  expect(getComputedStyle(glyph).opacity).toBe("1");
  expect(getComputedStyle(close).opacity).toBe("0");
  expect(getComputedStyle(close).pointerEvents).toBe("none");

  const widthBefore = row.getBoundingClientRect().width;
  await userEvent.hover(open);
  await expect.poll(() => getComputedStyle(close).opacity).toBe("1");
  expect(getComputedStyle(glyph).opacity).toBe("0");
  expect(getComputedStyle(close).pointerEvents).toBe("auto");
  expect(row.getBoundingClientRect().width).toBe(widthBefore);
  expect(glyph.getBoundingClientRect().toJSON()).toEqual(glyphRect.toJSON());
  expect(close.getBoundingClientRect().toJSON()).toEqual(closeRect.toJSON());
  await userEvent.click(close);
  expect(onClose).toHaveBeenCalledExactlyOnceWith(tab.id);
  screen.unmount();
  host.remove();
});

test("a tab outside any split group renders no split glyph", async () => {
  const screen = await render(TabRow, {
    tab: tabFixture({ title: "Plain" }),
    active: false,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  expect(screen.container.querySelector(".tab-split")).toBeNull();
  screen.unmount();
});
