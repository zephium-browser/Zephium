import { describe, expect, it } from "vitest";
import { answerWinner, chartColumn, composeAnswer, namedIn, sheetBars } from "../lib/answer";
import { ownPicture, sharedPictures } from "../lib/likeness";
import { namesCurrency, priceText } from "../lib/price";
import { ratingParts } from "../lib/rating";
import type { PickView, PicksView, ReplyView, SheetView } from "../lib/types";

const pick = (name: string, extra: Partial<PickView> = {}): PickView => ({
  name,
  facts: [],
  tags: [],
  recommended: false,
  ...extra,
});
const picks = (items: PickView[]): PicksView => ({
  id: "p",
  kind: "picks",
  facet: "product",
  items,
  sources: {},
});
const sheet = (rows: string[][], columns: SheetView["columns"]): SheetView => ({
  id: "s",
  kind: "sheet",
  columns,
  rows: rows.map((cells) => ({ cells })),
  sources: {},
});
const reply = (headline: string): ReplyView => ({
  id: "r",
  kind: "reply",
  headline,
  text: "",
  figures: [],
  points: [],
  sources: {},
});
const GPUS: SheetView["columns"] = [
  { label: "GPU", kind: "entity" },
  { label: "VRAM", kind: "text" },
  { label: "Memory bandwidth", kind: "number", unit: "GB/s", best: "max" },
];
const gpuRows = [
  ["RTX 4090", "24 GB GDDR6X", "1008"],
  ["RTX 5090", "32 GB GDDR7", "1792"],
  ["RTX 3090", "24 GB GDDR6X", "936"],
  ["Radeon RX 7900 XTX", "24 GB GDDR6", "960"],
];

describe("the answer's one winner", () => {
  it("is the thing the headline names by its own words", () => {
    const names = gpuRows.map(([name]) => ({ name: name! }));
    expect(namedIn("RTX 5090 is the strongest single-GPU choice", names)?.name).toBe("RTX 5090");
    // Words every candidate shares name none of them.
    expect(namedIn("An RTX card is the right choice", names)).toBeNull();
    expect(namedIn("Either the 5090 or the 4090", names)).toBeNull();
  });

  it("is the headline's thing over the one the picks marked", () => {
    const view = picks([
      pick("ADATA SC610 500GB", { recommended: true }),
      pick("WD My Passport SSD 500GB"),
    ]);
    const objects = [{ view }];
    expect(answerWinner(reply("WD My Passport SSD 500GB is the better buy"), objects)?.name).toBe(
      "WD My Passport SSD 500GB",
    );
    expect(answerWinner(reply("Here is what I found"), objects)?.name).toBe("ADATA SC610 500GB");
  });

  it("matches by candidate id when both sides carry one", () => {
    const view = picks([
      pick("SC610", { candidate: "a" }),
      pick("My Passport", { candidate: "b", recommended: true }),
    ]);
    const [shown] = composeAnswer(undefined, [{ view }]);
    expect(
      (shown!.view as PicksView).items.map((item) => [item.candidate, item.recommended]),
    ).toEqual([
      ["b", true],
      ["a", false],
    ]);
  });
});

describe("composeAnswer", () => {
  const CONTRACT = {
    recommended: "c-5090",
    candidates: gpuRows.map(([name]) => ({
      id: `c-${name!.split(" ").at(-1)!.toLowerCase()}`,
      name: name!,
    })),
  };

  it("takes the winner the run recorded over the one its headline names", () => {
    const [shown] = composeAnswer(
      reply("RTX 4090 is the best value"),
      [{ view: sheet(gpuRows, GPUS) }],
      CONTRACT,
    );
    const view = shown!.view as SheetView;
    expect(view.rows[0]!.cells[0]).toBe("RTX 5090");
    expect(view.rows[0]!.candidate).toBe("c-5090");
    expect(view.pick).toBe(0);
  });

  it("marks nothing when the recorded comparison recommends nothing", () => {
    const [shown] = composeAnswer(
      reply("RTX 5090 is the strongest single-GPU choice"),
      [{ view: sheet(gpuRows, GPUS) }],
      { ...CONTRACT, recommended: null },
    );
    expect((shown!.view as SheetView).pick).toBeUndefined();
    expect((shown!.view as SheetView).rows[0]!.cells[0]).toBe("RTX 4090");
  });

  it("knows a pick as its recorded candidate by its page before its name", () => {
    const view = picks([
      pick("SC610 500GB", { url: "https://www.ceneo.pl/112530671?ref=x" }),
      pick("WD My Passport", { url: "https://ceneo.pl/130948270", recommended: true }),
    ]);
    const [shown] = composeAnswer(undefined, [{ view }], {
      recommended: "sc610",
      candidates: [
        { id: "wd", name: "WD My Passport SSD 500GB", url: "https://www.ceneo.pl/130948270" },
        { id: "sc610", name: "ADATA SC610 500GB", url: "https://www.ceneo.pl/112530671" },
      ],
    });
    expect(
      (shown!.view as PicksView).items.map((item) => [item.candidate, item.recommended]),
    ).toEqual([
      ["sc610", true],
      ["wd", false],
    ]);
  });

  it("puts the winner first and marks it the same in every object", () => {
    const [shown] = composeAnswer(reply("RTX 5090 is the strongest single-GPU choice"), [
      { view: sheet(gpuRows, GPUS) },
    ]);
    const view = shown!.view as SheetView;
    expect(view.rows[0]!.cells[0]).toBe("RTX 5090");
    expect(view.pick).toBe(0);
  });

  it("never marks a row when no winner is named", () => {
    const [shown] = composeAnswer(reply("Four cards compared"), [{ view: sheet(gpuRows, GPUS) }]);
    expect((shown!.view as SheetView).pick).toBeUndefined();
    expect((shown!.view as SheetView).rows[0]!.cells[0]).toBe("RTX 4090");
  });

  it("folds a table into the picks naming the same things, without repeating a fact", () => {
    const set = picks([
      pick("WD My Passport SSD 500GB", {
        facts: [{ label: "Read speed", value: "1,050 MB/s", kind: "text" }],
      }),
      pick("ADATA SC610 500GB"),
      pick("Fanxiang FF952 512GB"),
    ]);
    const table = sheet(
      [
        ["WD My Passport SSD 500GB", "1050", "5 years"],
        ["ADATA SC610 500GB", "550", "3 years"],
      ],
      [
        { label: "Drive", kind: "entity" },
        { label: "Read speed", kind: "number", unit: "MB/s" },
        { label: "Warranty", kind: "text" },
      ],
    );
    const shown = composeAnswer(undefined, [{ view: set }, { view: table }]);
    expect(shown).toHaveLength(1);
    const [wd, sc610] = (shown[0]!.view as PicksView).items;
    expect(wd!.facts.map((fact) => fact.label)).toEqual(["Read speed", "Warranty"]);
    expect(sc610!.facts.map((fact) => [fact.label, fact.value])).toEqual([
      ["Read speed (MB/s)", "550"],
      ["Warranty", "3 years"],
    ]);
  });

  it("folds picks into a wider table, keeping every candidate", () => {
    const set = picks([
      pick("RTX 5090", { price: { display: "$1,999", amount: 1999, currency: "USD" } }),
      pick("RTX 4080 Super", { price: { display: "$999", amount: 999, currency: "USD" } }),
    ]);
    const shown = composeAnswer(undefined, [{ view: sheet(gpuRows, GPUS) }, { view: set }]);
    expect(shown).toHaveLength(1);
    const view = shown[0]!.view as SheetView;
    expect(view.columns.at(-1)).toMatchObject({ label: "Price", kind: "money", currency: "USD" });
    expect(view.rows.map((row) => row.cells[0])).toContain("RTX 4080 Super");
  });

  it("charts three or more prices in one currency, never a set it cannot compare", () => {
    const priced = (amount: number, currency = "PLN") => ({
      display: `${amount} zł`,
      amount,
      currency,
    });
    const three = picks([
      pick("A", { price: priced(342) }),
      pick("B", { price: priced(359) }),
      pick("C", { price: priced(398) }),
    ]);
    expect((composeAnswer(undefined, [{ view: three }])[0]!.view as PicksView).chart).toBe(true);
    const mixed = picks([
      pick("A", { price: priced(342) }),
      pick("B", { price: priced(359, "EUR") }),
      pick("C", { price: priced(398) }),
    ]);
    expect(
      (composeAnswer(undefined, [{ view: mixed }])[0]!.view as PicksView).chart,
    ).toBeUndefined();
    const part = composeAnswer(undefined, [{ view: three, part: "helper" }]);
    expect((part[0]!.view as PicksView).chart).toBeUndefined();
  });

  it("fills a money column's currency from the run's one currency", () => {
    const set = picks([
      pick("Elsewhere", { price: { display: "359 zł", amount: 359, currency: "PLN" } }),
    ]);
    const table = sheet(
      [
        ["X", "100"],
        ["Y", "120"],
      ],
      [
        { label: "Item", kind: "entity" },
        { label: "Price", kind: "money" },
      ],
    );
    const shown = composeAnswer(undefined, [{ view: set }, { view: table }]);
    const view = shown.find((object) => object.view.kind === "sheet")!.view as SheetView;
    expect(view.columns[1]).toMatchObject({ currency: "PLN" });
  });
});

describe("chartColumn", () => {
  it("draws the column marked best, the pick lit", () => {
    const view = { ...sheet(gpuRows, GPUS), pick: 1 };
    expect(chartColumn(view)).toBe(2);
    const bars = sheetBars({ ...view, chart: 2 });
    expect(bars?.label).toBe("Memory bandwidth (GB/s)");
    expect(bars?.entries.map((entry) => [entry.name, entry.value, entry.pick])).toEqual([
      ["RTX 4090", 1008, false],
      ["RTX 5090", 1792, true],
      ["RTX 3090", 936, false],
      ["Radeon RX 7900 XTX", 960, false],
    ]);
  });

  it("reads a text column whose figures share one unit", () => {
    const columns: SheetView["columns"] = [
      { label: "GPU", kind: "entity" },
      { label: "Bandwidth", kind: "text" },
    ];
    const view = sheet(
      [
        ["RTX 5090", "1,792 GB/s"],
        ["RTX 4090", "1,008 GB/s"],
        ["RX 7900 XTX", "960 GB/s"],
      ],
      columns,
    );
    expect(chartColumn(view)).toBe(1);
    expect(sheetBars({ ...view, chart: 1 })?.entries.map((entry) => entry.display)).toEqual([
      "1,792 GB/s",
      "1,008 GB/s",
      "960 GB/s",
    ]);
    const mixed = sheet(
      [
        ["A", "32 GB"],
        ["B", "1008 GB/s"],
        ["C", "Fast"],
      ],
      columns,
    );
    expect(chartColumn(mixed)).toBeUndefined();
  });

  it("draws nothing for fewer than three things or one value", () => {
    expect(chartColumn(sheet(gpuRows.slice(0, 2), GPUS))).toBeUndefined();
    expect(
      chartColumn(
        sheet(
          [
            ["A", "", "10"],
            ["B", "", "10"],
            ["C", "", "10"],
          ],
          GPUS,
        ),
      ),
    ).toBeUndefined();
  });
});

describe("priceText", () => {
  it("keeps a price that names its currency as written", () => {
    expect(priceText({ display: "342,42 zł", amount: 342.42, currency: "PLN" })).toBe("342,42 zł");
    expect(priceText({ display: "$1,999", currency: "USD" })).toBe("$1,999");
    expect(namesCurrency("1 299 PLN")).toBe(true);
  });

  it("gives a bare amount its currency, keeping the period", () => {
    expect(priceText({ display: "1999", amount: 1999, currency: "USD" })).toBe("$1,999.00");
    expect(priceText({ display: "89 / night", currency: "EUR" })).toBe("€89.00 / night");
  });

  it("leaves a price with no currency anywhere as written", () => {
    expect(priceText({ display: "359" })).toBe("359");
    expect(priceText({ display: "Free", currency: "USD" })).toBe("Free");
  });
});

describe("ratingParts", () => {
  it("reads a five-point rating with its count, no scale", () => {
    expect(ratingParts({ value: 4.94, max: 5, count: 559 })).toEqual({
      value: "4.94",
      scale: "",
      count: "559",
    });
    expect(ratingParts({ value: 4.85, max: 5, count: 1864 })).toEqual({
      value: "4.85",
      scale: "",
      count: "1,864",
    });
  });

  it("names any other scale", () => {
    expect(ratingParts({ value: 8.6, max: 10 })).toEqual({ value: "8.6", scale: "/10", count: "" });
  });
});

describe("a thing's own picture", () => {
  it("is a picture from the site it was read on, a shop's image host included", () => {
    const listing = "https://allegro.pl/oferta/wd-my-passport-ssd-500gb-15622093318";
    expect(ownPicture("https://a.allegroimg.com/original/11/wd.jpg", [listing])).toBe(true);
    expect(
      ownPicture("https://m.media-amazon.com/images/I/71.jpg", ["https://www.amazon.de/dp/B08"]),
    ).toBe(true);
  });

  it("is never another site's picture, an icon or a logo", () => {
    const listing = "https://allegro.pl/oferta/adata-se880-500gb-12840553917";
    expect(ownPicture("https://www.apple.com/v/iphone/home/images/hero.jpg", [listing])).toBe(
      false,
    );
    expect(ownPicture("https://allegro.pl/favicon.ico", [listing])).toBe(false);
    expect(ownPicture("https://allegro.pl/static/logo/allegro.svg", [listing])).toBe(false);
  });

  it("is any photo but an icon when the thing names no page to check it against", () => {
    expect(ownPicture("https://a0.muscache.com/im/pictures/loft.jpg", [null, undefined])).toBe(
      true,
    );
    expect(ownPicture("https://example.com/favicon.ico", [])).toBe(false);
  });

  it("is never a picture two things claim", () => {
    const banner = "https://allegro.pl/banner.jpg";
    const shared = sharedPictures([
      { name: "ADATA SC610", pictures: [banner, "https://allegro.pl/sc610.jpg"] },
      { name: "WD My Passport", pictures: [banner] },
    ]);
    expect([...shared]).toEqual([banner]);
  });
});
