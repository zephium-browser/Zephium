import { afterEach, expect, test } from "vitest";
import "$styles/global.css";
import { captureFrom, playTo } from "../plate-glide";

const hosts: HTMLElement[] = [];
function list() {
  const host = document.createElement("div");
  host.dataset.glideHost = "";
  host.style.cssText = "position:relative;width:180px";
  hosts.push(host);
  document.body.append(host);
  const row = () => {
    const item = document.createElement("div");
    item.dataset.plate = "";
    item.style.height = "32px";
    host.append(item);
    return item;
  };
  return { host, a: row(), b: row(), c: row() };
}

afterEach(async () => {
  for (const host of hosts.splice(0)) {
    const animations = host.getAnimations({ subtree: true });
    for (const animation of animations) animation.finish();
    await Promise.all(animations.map((animation) => animation.finished));
    host.remove();
  }
});

test("reopening a list starts at its own selection even if the old one was moving", () => {
  const first = list();
  playTo(captureFrom(first.a), first.b);
  first.host.remove();

  const next = list();
  playTo(captureFrom(next.a), next.b);
  expect(next.b.hasAttribute("data-gliding")).toBe(true);
});

test("simultaneous selections in different lists stay independent", () => {
  const tabs = list();
  const settings = list();
  playTo(captureFrom(tabs.a), tabs.b);
  playTo(captureFrom(settings.a), settings.b);
  expect(tabs.b.hasAttribute("data-gliding")).toBe(true);
  expect(settings.b.hasAttribute("data-gliding")).toBe(true);
});

test("a missing or replaced selection cannot borrow a previous flight", () => {
  const { host, a, b, c } = list();
  playTo(captureFrom(a), b);
  expect(captureFrom(null)).toBeNull();
  b.remove();
  expect(captureFrom(c)?.rect.top).toBe(c.getBoundingClientRect().top);
  expect(host.querySelector(".selection-glide")).toBeNull();
});

test("a list replaced between the two measurements shows its selection immediately", () => {
  const tabs = list();
  const origin = captureFrom(tabs.a);
  const next = list();
  tabs.host.remove();
  playTo(origin, next.c);
  expect(next.host.querySelector(".selection-glide")).toBeNull();
  expect(next.c.hasAttribute("data-gliding")).toBe(false);
});

test("turning on reduced motion hands back the current plate", () => {
  const { host, a, b, c } = list();
  const root = document.documentElement;
  const previous = root.dataset.reduceMotion;
  try {
    const origin = captureFrom(a);
    playTo(origin, b);
    expect(b.hasAttribute("data-gliding")).toBe(true);
    root.dataset.reduceMotion = "true";
    expect(captureFrom(b)).toBeNull();
    expect(b.hasAttribute("data-gliding")).toBe(false);
    playTo(origin, c);
    expect(host.querySelector(".selection-glide")).toBeNull();
  } finally {
    if (previous === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = previous;
  }
});

test("a rapid change in the same list starts where the plate is drawn", async () => {
  const { host, a, b, c } = list();
  playTo(captureFrom(a), b);
  const first = host.querySelector<HTMLElement>(".selection-glide")!;
  const top = first.getBoundingClientRect().top;
  const from = captureFrom(b);
  expect(from?.rect.top).toBe(top);
  playTo(from, c);
  expect(b.hasAttribute("data-gliding")).toBe(false);
  expect(c.hasAttribute("data-gliding")).toBe(true);
  expect(host.querySelectorAll(".selection-glide")).toHaveLength(1);
  await expect.poll(() => c.hasAttribute("data-gliding")).toBe(false);
  expect(host.querySelector(".selection-glide")).toBeNull();
});
