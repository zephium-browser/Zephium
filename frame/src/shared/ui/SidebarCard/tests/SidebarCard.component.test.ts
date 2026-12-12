import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import SidebarCard from "../SidebarCard.svelte";

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

test("the in-app reduce-motion switch stills the card", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  const screen = await render(SidebarCard, {
    props: {
      title: "Zephium updated to 1.0.1",
      detail: "Restart to finish",
      dismissLabel: "Dismiss",
      ondismiss: () => {},
    },
  });
  const card = screen.container.querySelector<HTMLElement>(".sidebar-card")!;
  expect(getComputedStyle(card).animationName).toBe("none");
  expect(getComputedStyle(card).transitionProperty).toBe("none");
});

test("the in-app reduce-motion switch stills the updating spinner", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  const screen = await render(SidebarCard, {
    props: { variant: "pill", title: "Updating…", pending: true },
  });
  const orbit = screen.container.querySelector<HTMLElement>(".orbit")!;
  expect(getComputedStyle(orbit).animationName).toBe("none");
  expect(getComputedStyle(orbit).opacity).toBe("0.6");
});
