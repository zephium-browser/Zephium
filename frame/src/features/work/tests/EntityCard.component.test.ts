import { expect, test } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import EntityCard from "../components/board/EntityCard.svelte";

const entity = {
  key: "acme",
  facet: "company" as const,
  name: "Acme",
  descriptor: "Widgets",
  facts: [],
};

test("pressing the card that opened its details closes them again", async () => {
  const screen = await render(EntityCard, { entity, sources: {} });
  const face = screen.getByRole("button", { name: "Acme" });
  await face.click();
  await expect.element(screen.getByRole("dialog", { name: "Acme" })).toBeVisible();
  await face.click();
  await expect.poll(() => screen.container.querySelector(".popover")).toBeNull();
});

test("a press outside the card still closes its details", async () => {
  const screen = await render(EntityCard, { entity, sources: {} });
  await screen.getByRole("button", { name: "Acme" }).click();
  await expect.element(screen.getByRole("dialog", { name: "Acme" })).toBeVisible();
  await userEvent.click(document.body);
  await expect.poll(() => screen.container.querySelector(".popover")).toBeNull();
});
