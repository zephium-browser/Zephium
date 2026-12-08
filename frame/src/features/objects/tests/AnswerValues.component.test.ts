import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import PickCard from "../components/full/PickCard.svelte";
import Picks from "../components/full/Picks.svelte";
import Reply from "../components/full/Reply.svelte";
import Sheet from "../components/full/Sheet.svelte";
import type { PickView, ReplyView, SheetView } from "../lib/types";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ faviconProbe: async () => true });
});

// Every site has a mark in the cache here, so only the rule decides whether one shows.
vi.mock("$domain/favicons", async (original) => {
  const actual = await original<typeof import("$domain/favicons")>();
  const image = new ImageData(new Uint8ClampedArray(32 * 32 * 4).fill(200), 32, 32);
  return {
    ...actual,
    favicons: { ...actual.favicons, forPage: () => ({ image, tone: "mid" as const }) },
  };
});

const pick = (extra: Partial<PickView>): PickView => ({
  name: "ADATA SC610 500GB",
  facts: [],
  tags: [],
  recommended: false,
  ...extra,
});
const text = (element: Element | null | undefined) =>
  element?.textContent?.replace(/\s+/gu, " ").trim();
/** A rating as it reads on screen: its value, a star where the scale is five, its count. */
const read = (rating: Element | null | undefined) =>
  rating
    ? [
        text(rating.querySelector(".value")),
        rating.querySelector(".star svg") ? "★" : "",
        text(rating.querySelector(".count")) ?? "",
      ]
        .filter(Boolean)
        .join(" ")
    : null;

test("a rating reads as its value, one star and its count; never dots", async () => {
  const screen = await render(PickCard, {
    pick: pick({ rating: { value: 4.94, max: 5, count: 559 } }),
    product: true,
  });
  const rating = screen.container.querySelector(".rating");
  expect(read(rating)).toBe("4.94 ★ (559)");
  expect(rating?.getAttribute("aria-label")).toMatch(/4\.94.*559/u);
  expect(screen.container.querySelector(".dots, .stars")).toBeNull();
  await screen.unmount();
});

test("a ten-point rating names its scale instead of a star", async () => {
  const screen = await render(PickCard, {
    pick: pick({ rating: { value: 8.6, max: 10, count: 212 } }),
  });
  expect(read(screen.container.querySelector(".rating"))).toBe("8.6/10 (212)");
  await screen.unmount();
});

test("a bare score with no known scale stays plain text", async () => {
  const screen = await render(PickCard, {
    pick: pick({ facts: [{ label: "Seller score", value: "99.2", kind: "text" }] }),
  });
  expect(screen.container.querySelector(".rating")).toBeNull();
  expect(text(screen.container.querySelector("dl"))).toContain("Seller score 99.2");
  await screen.unmount();
});

test("a table's bare score reads as text, a rated cell as a rating", async () => {
  const object: SheetView = {
    id: "s",
    kind: "sheet",
    columns: [
      { label: "Drive", kind: "entity" },
      { label: "Rating", kind: "rating" },
    ],
    rows: [
      { cells: ["ADATA SC610 500GB", "4.94/5 (559)"] },
      { cells: ["Fanxiang FF952 512GB", "4.9"] },
    ],
    sources: {},
  };
  const screen = await render(Sheet, { object, centre: true });
  const ratings = [...screen.container.querySelectorAll(".rating")].map(read);
  expect(ratings).toEqual(["4.94 ★ (559)"]);
  expect([...screen.container.querySelectorAll(".text")].map(text)).toContain("4.9");
  await screen.unmount();
});

test("a price always carries its currency", async () => {
  const screen = await render(PickCard, {
    pick: pick({ price: { display: "342.42", amount: 342.42, currency: "PLN" } }),
  });
  expect(text(screen.container.querySelector(".price"))).toMatch(/PLN|zł/u);
  await screen.unmount();
  const written = await render(PickCard, {
    pick: pick({ price: { display: "342,42 zł", amount: 342.42, currency: "PLN" } }),
  });
  expect(text(written.container.querySelector(".price"))).toBe("342,42 zł");
  await written.unmount();
});

test("a long figure wraps whole at one size with the others, never cut", async () => {
  const object: ReplyView = {
    id: "r",
    kind: "reply",
    headline: "RTX 5090 is the strongest single-GPU choice for local AI",
    text: "",
    figures: [
      { label: "VRAM", value: "32 GB GDDR7 on a 512-bit bus" },
      { label: "Bandwidth", value: "1,792 GB/s" },
    ],
    points: [],
    sources: {},
  };
  const screen = await render(Reply, { object });
  screen.container.style.width = "360px";
  const values = [...screen.container.querySelectorAll<HTMLElement>(".figures .value")];
  expect(values.map((value) => value.textContent)).toEqual([
    "32 GB GDDR7 on a 512-bit bus",
    "1,792 GB/s",
  ]);
  expect(new Set(values.map((value) => getComputedStyle(value).fontSize)).size).toBe(1);
  for (const value of values) {
    expect(getComputedStyle(value).textOverflow).not.toBe("ellipsis");
    expect(value.scrollWidth).toBeLessThanOrEqual(value.clientWidth + 1);
  }
  await screen.unmount();
});

test("a product shows its maker's logo, never a shop's or an unknown site's mark", async () => {
  const maker = await render(PickCard, { pick: pick({ logo: "adata.com" }), product: true });
  expect(maker.container.querySelector(".mark")).not.toBeNull();
  await maker.unmount();
  const shop = await render(PickCard, { pick: pick({ logo: "allegro.pl" }), product: true });
  expect(shop.container.querySelector(".mark")).toBeNull();
  await shop.unmount();
});

test("a table never stands a cited site's mark in for a product's logo", async () => {
  const object: SheetView = {
    id: "s",
    kind: "sheet",
    columns: [
      { label: "Drive", kind: "entity" },
      { label: "Price", kind: "money", currency: "PLN" },
    ],
    rows: [
      {
        cells: ["GOODRAM HL200 512GB", "289"],
        sources: ["shop"],
      },
      { cells: ["ADATA SC610 500GB", "342.42"], entity: { logo: "adata.com" } },
    ],
    sources: {
      shop: { key: "shop", label: "HL200", url: "https://goodram-shop.example.com/hl200" },
    },
  };
  const screen = await render(Sheet, { object, centre: true });
  expect(screen.container.querySelectorAll(".mark")).toHaveLength(1);
  await screen.unmount();
});

test("the recommended thing is the one marked, and the price bars light it", async () => {
  const priced = (name: string, amount: number, recommended = false): PickView =>
    pick({ name, price: { display: `${amount} zł`, amount, currency: "PLN" }, recommended });
  const screen = await render(Picks, {
    object: {
      id: "p",
      kind: "picks",
      facet: "product",
      items: [
        priced("WD My Passport SSD 500GB", 359, true),
        priced("ADATA SC610 500GB", 342),
        priced("Fanxiang FF952 512GB", 398),
      ],
      sources: {},
      chart: true,
    },
  });
  const lit = screen.container.querySelector(".bars li.pick .name");
  expect(text(lit)).toBe("WD My Passport SSD 500GB");
  expect(screen.container.querySelectorAll(".bars li")).toHaveLength(3);
  await screen.unmount();
});

test("a card without a photo keeps its neighbours' picture well, never a borrowed photo", async () => {
  const photo = {
    src: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
  };
  const screen = await render(Picks, {
    object: {
      id: "p",
      kind: "picks",
      facet: "product",
      items: [
        pick({ name: "WD My Passport SSD 500GB", picture: photo }),
        pick({ name: "ADATA SC610 500GB", picture: photo }),
        pick({ name: "ADATA SE880 500GB", logo: "adata.com" }),
      ],
      sources: {},
    },
  });
  const cards = [...screen.container.querySelectorAll<HTMLElement>(".pick")];
  const bare = cards[2]!;
  expect(bare.querySelector(".photo.well")).not.toBeNull();
  expect(bare.querySelector(".photo > canvas, .photo > img")).toBeNull();
  expect(bare.querySelector(".photo.well .mark")).not.toBeNull();
  expect(bare.querySelector("header .mark")).toBeNull();
  expect(bare.querySelector(".photo")!.getBoundingClientRect().height).toBeCloseTo(
    cards[0]!.querySelector(".photo")!.getBoundingClientRect().height,
    0,
  );
  await screen.unmount();
});
