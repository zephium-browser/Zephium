import { describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import Toast from "../Toast.svelte";

describe("Toast", () => {
  it("announces errors as alerts and everything else as status", async () => {
    const danger = await render(Toast, { message: "Nope", tone: "danger", closeLabel: "Dismiss" });
    await expect.element(danger.getByRole("alert")).toHaveTextContent("Nope");
    await danger.unmount();

    const ok = await render(Toast, { message: "Saved", tone: "success", closeLabel: "Dismiss" });
    await expect.element(ok.getByRole("status")).toHaveTextContent("Saved");
  });

  it("runs its action and dismisses on request", async () => {
    const onaction = vi.fn();
    const onclose = vi.fn();
    const screen = await render(Toast, {
      message: "Restart to apply",
      actionLabel: "Restart now",
      closeLabel: "Dismiss",
      onaction,
      onclose,
    });
    await screen.getByRole("button", { name: "Restart now" }).click();
    expect(onaction).toHaveBeenCalledTimes(1);
    await screen.getByRole("button", { name: "Dismiss" }).click();
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("auto-dismisses only when given a duration", async () => {
    const onclose = vi.fn();
    await render(Toast, { message: "Quick", duration: 60, closeLabel: "Dismiss", onclose });
    await vi.waitFor(() => expect(onclose).toHaveBeenCalledTimes(1));

    const sticky = vi.fn();
    await render(Toast, { message: "Stays", closeLabel: "Dismiss", onclose: sticky });
    await new Promise((resolve) => setTimeout(resolve, 150));
    expect(sticky).not.toHaveBeenCalled();
  });
});
