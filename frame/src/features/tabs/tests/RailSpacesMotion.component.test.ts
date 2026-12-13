import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import RailSpaces from "../components/RailSpaces.svelte";
import type { SpaceView } from "$shared/ipc/bindings";

const fixture = vi.hoisted(() => ({
  active: { id: "space", name: "Main", icon: null, color: 0, theme: null, tabs: 0, previews: [] },
}));
const active: SpaceView = fixture.active;
vi.mock("$domain/tabs", () => ({ tabs: { spaces: () => [fixture.active] } }));
vi.mock("../lib/space-requests.svelte", () => ({ openInColumn: () => {} }));

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

test("the in-app reduce-motion switch stills the space stack's entrance", async () => {
  const screen = await render(RailSpaces, { active });
  await screen.getByRole("button", { name: "Spaces — Main" }).click();
  const row = screen.container.querySelector<HTMLElement>(".rail-space");
  if (!(row instanceof HTMLElement)) throw new Error("the space stack draws its rows");
  expect(getComputedStyle(row).animationName).toContain("rail-space-in");

  document.documentElement.dataset.reduceMotion = "true";

  expect(getComputedStyle(row).animationName).toBe("none");
});
