import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import MediaLift from "../components/MediaLift.svelte";
import type { CanvasItem } from "../lib/canvas-model";

const open = vi.hoisted(() => vi.fn());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ mediaOpen: open });
});

const profile = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
const resource = "01ARZ3NDEKTSV4RRFFQ69G5FA1";

function attachment(kind: "image" | "pdf" = "pdf", digest = "a".repeat(64)) {
  const title = kind === "pdf" ? "notes.pdf" : "notes.png";
  const mime = kind === "pdf" ? "application/pdf" : "image/png";
  const item: CanvasItem = {
    id: "document",
    title,
    kind,
    type: "media",
    detail: mime,
    status: "",
    media: {
      profile,
      asset: {
        version: 1,
        kind,
        mime,
        bytes: 2048,
        digest,
        name: title,
        origin: { kind: "imported" },
      },
    },
  };
  return { profile, resource, item, meta: mime };
}

test("a pending open ignores a second press and a refused file can be retried", async () => {
  let refuse!: () => void;
  open
    .mockReset()
    .mockReturnValueOnce(
      new Promise((resolve) => {
        refuse = () => resolve({ status: "ok", data: false });
      }),
    )
    .mockResolvedValueOnce({ status: "ok", data: true });
  const screen = await render(MediaLift, attachment());
  const button = screen.getByRole("button", { name: "Open with default app" });
  await button.click();
  await expect.element(button).toBeDisabled();
  (button.element() as HTMLButtonElement).click();
  expect(open).toHaveBeenCalledExactlyOnceWith(profile, resource);
  refuse();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("The file could not be opened.");
  await button.click();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  await expect.element(button).toBeEnabled();
  expect(open).toHaveBeenCalledTimes(2);
});

test("a failed native reply or transport leaves the action available", async () => {
  open
    .mockReset()
    .mockResolvedValueOnce({ status: "error", error: null })
    .mockRejectedValueOnce(new Error("unavailable"));
  const screen = await render(MediaLift, attachment());
  const button = screen.getByRole("button");
  for (let attempt = 0; attempt < 2; attempt++) {
    await button.click();
    await expect.element(screen.getByRole("alert")).toBeVisible();
    await expect.element(button).toBeEnabled();
  }
  expect(open).toHaveBeenCalledTimes(2);
});

test("a broken preview or a different profile never offers an external open", async () => {
  open.mockClear();
  const screen = await render(MediaLift, attachment("image"));
  const img = screen.container.querySelector("img")!;
  expect(img.getAttribute("src")).toContain("?w=1600");
  img.dispatchEvent(new Event("error"));
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(screen.container.querySelector("button, img")).toBeNull();
  await screen.unmount();
  for (const props of [
    attachment("image", "bad"),
    { ...attachment(), profile: "01ARZ3NDEKTSV4RRFFQ69G5FA2" },
  ]) {
    const next = await render(MediaLift, props);
    await expect.element(next.getByRole("alert")).toBeVisible();
    expect(next.container.querySelector("button, img")).toBeNull();
    await next.unmount();
  }
  expect(open).not.toHaveBeenCalled();
});
