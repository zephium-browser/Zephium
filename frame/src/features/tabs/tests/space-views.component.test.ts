import { expect, test } from "vitest";
import { commands } from "vitest/browser";
// SpaceFlowBody already has the messages for its loading and failure states.
// Load the generated catalog before intercepting the lazy view's request.
import "$shared/i18n/messages";
import { loadEditor, loadSwitcher } from "../components/space-views";

declare module "vitest/browser" {
  interface BrowserCommands {
    failSpaceView: (view: "SpaceEditor" | "SpaceSwitcher") => Promise<void>;
  }
}

test.each([
  ["SpaceEditor", loadEditor],
  ["SpaceSwitcher", loadSwitcher],
] as const)(
  "%s can recover a failed module request without reloading the page",
  async (view, load) => {
    await commands.failSpaceView(view);
    await expect(load()).rejects.toThrow();
    const recovered = await load();
    expect(recovered.default).toBeTypeOf("function");
    expect(await load()).toBe(recovered);
  },
);
