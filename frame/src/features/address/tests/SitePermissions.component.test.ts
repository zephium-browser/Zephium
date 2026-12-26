import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { SitePermissionsView } from "$shared/ipc/bindings";
import SitePermissions from "../components/SitePermissions.svelte";

const native = vi.hoisted(() => ({
  list: vi.fn<(origin?: string) => Promise<SitePermissionsView | null>>(),
  set: vi.fn(async (..._args: unknown[]) => true),
}));
vi.mock("$domain/permissions", () => ({
  sitePermissions: { list: native.list, set: native.set },
}));

beforeEach(() => vi.clearAllMocks());

const KINDS = ["camera", "microphone", "geolocation", "popups"] as const;
function view(entries: SitePermissionsView["entries"] = []): SitePermissionsView {
  return { private: false, complete: true, kinds: [...KINDS], entries };
}
const CAMERA = {
  origin: "https://meet.example",
  kind: "camera",
  decision: "allow",
  scheme: null,
} as const;

test("another site's decisions are not shown, or reset, while its own are read", async () => {
  native.list.mockResolvedValueOnce(view([CAMERA]));
  const screen = await render(SitePermissions, { origin: "https://meet.example", open: true });
  const camera = screen.getByRole("radiogroup", { name: "Camera" });
  await expect.element(camera.getByRole("radio", { name: "Allow" })).toBeChecked();
  await expect
    .element(screen.getByRole("button", { name: "Reset permissions" }))
    .toBeInTheDocument();

  let finish!: (next: SitePermissionsView | null) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  await screen.rerender({ origin: "https://other.example", open: true });

  await expect.element(screen.getByRole("radiogroup", { name: "Camera" })).not.toBeInTheDocument();
  await expect
    .element(screen.getByRole("button", { name: "Reset permissions" }))
    .not.toBeInTheDocument();
  expect(native.set).not.toHaveBeenCalled();
  finish(view());
});

test("reset stops when the panel changes sites during a write", async () => {
  native.list.mockResolvedValueOnce(view([CAMERA, { ...CAMERA, kind: "microphone" }]));
  let finish!: (ok: boolean) => void;
  const write = new Promise<boolean>((resolve) => (finish = resolve));
  native.set.mockReturnValueOnce(write);
  const screen = await render(SitePermissions, { origin: CAMERA.origin, open: true });
  await screen.getByRole("button", { name: "Reset permissions" }).click();
  expect(native.set).toHaveBeenCalledWith(CAMERA.origin, "camera", null);

  native.list.mockResolvedValueOnce(view());
  await screen.rerender({ origin: "https://other.example", open: true });
  finish(false);
  await write;
  expect(native.set).toHaveBeenCalledTimes(1);
  expect(native.list).toHaveBeenCalledTimes(2);
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
});
