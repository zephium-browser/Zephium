import "$styles/global.css";
import { flushSync } from "svelte";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import type { CanvasItem } from "../lib/canvas-model";
import { canvasNoteCover } from "../lib/canvas-context";
import NoteCard from "../components/cards/NoteCard.svelte";

const png =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
const item: CanvasItem = {
  id: "card",
  type: "note",
  title: "Reference",
  kind: "Note",
  detail: "1000",
  status: "",
  note: { id: "first", preview: "A few words below the image." },
};

test("a note card shows its own cover and keeps its words when the image fails", async () => {
  const covers = new Map([
    ["first", { src: png, alt: "First sketch" }],
    ["second", { src: png, alt: "Second sketch" }],
  ]);
  const screen = await render(NoteCard, {
    props: { item, selected: false },
    context: new Map([[canvasNoteCover, (id: string) => covers.get(id)]]),
  });
  screen.container.style.width = "270px";
  screen.container.style.height = "180px";
  const picture = () => screen.container.querySelector<HTMLImageElement>("img:not([hidden])");
  expect(picture()?.alt).toBe("First sketch");
  await expect.poll(() => picture()?.naturalWidth).toBe(1);
  await expect.element(screen.getByText(item.note!.preview)).toBeVisible();
  const first = picture()!;
  const label = screen.container.querySelector("p")!;
  const controls = screen.container.querySelector("footer")!;
  const card = screen.container.querySelector("article")!.getBoundingClientRect();
  const bounds = first.getBoundingClientRect();
  expect(bounds.height).toBeGreaterThan(24);
  expect(bounds.bottom).toBeLessThanOrEqual(label.getBoundingClientRect().top);
  expect(controls.getBoundingClientRect().bottom).toBeLessThanOrEqual(card.bottom);
  flushSync(() => first.dispatchEvent(new Event("error")));
  expect(picture()).toBeNull();
  expect(first.getBoundingClientRect().height).toBe(0);
  await expect.element(screen.getByText(item.note!.preview)).toBeVisible();
  await screen.rerender({ item: { ...item, note: { id: "second", preview: "" } } });
  expect(picture()?.alt).toBe("Second sketch");
  flushSync(() => first.dispatchEvent(new Event("error")));
  expect(picture()?.alt).toBe("Second sketch");
  await screen.rerender({ item: { ...item, unavailable: true } });
  expect(picture()).toBeNull();
  await screen.unmount();
});
