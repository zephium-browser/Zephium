import { parseRating } from "./rating";
import { cellOrder, figure, numeric } from "./sheet";
import type { PickView, PicksView, ReplyView, SheetColumn, SheetRow, SheetView } from "./types";

type Shown = { view: { kind: string }; part?: string };

const key = (name: string) =>
  name
    .toLocaleLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
const words = (name: string) => key(name).split(" ").filter(Boolean);
const picksOf = (view: { kind: string }): view is PicksView => view.kind === "picks";
const sheetOf = (view: { kind: string }): view is SheetView => view.kind === "sheet";
/** Things one picks among: never flights, videos or articles laid out as cards. */
const choosing = (view: PicksView) =>
  view.facet !== "flight" && view.facet !== "video" && view.facet !== "article";

type Candidate = { name: string; candidate?: string };
const rowsOf = (sheet: SheetView): Candidate[] =>
  sheet.rows.map((row) => ({
    name: row.cells[0] ?? "",
    ...(row.candidate ? { candidate: row.candidate } : {}),
  }));
const same = (a: Candidate, b: Candidate) =>
  a.candidate && b.candidate ? a.candidate === b.candidate : key(a.name) === key(b.name);

/**
 * The one thing a verdict names: the candidate whose own words (a model
 * number, a maker no other candidate shares) the headline says, when it says
 * exactly one's.
 */
export function namedIn(headline: string, candidates: readonly Candidate[]): Candidate | null {
  const said = new Set(words(headline));
  const all = candidates.map((candidate) => words(candidate.name));
  const own = all.map((mine, index) =>
    mine.filter(
      (word) =>
        (word.length >= 3 || /\d/u.test(word)) &&
        all.every((theirs, other) => other === index || !theirs.includes(word)),
    ),
  );
  const named = candidates.filter((_, index) => own[index]!.some((word) => said.has(word)));
  return named.length === 1 ? named[0]! : null;
}

/**
 * An older run's one recommended thing, for runs that recorded no comparison:
 * the one its headline names, else the one its picks mark, never guessed from
 * the figures.
 */
export function answerWinner(
  reply: ReplyView | undefined,
  objects: readonly Shown[],
): Candidate | null {
  const answer = objects.filter((object) => !object.part).map((object) => object.view);
  const candidates = answer.flatMap((view): Candidate[] =>
    picksOf(view) && choosing(view) ? [...view.items] : sheetOf(view) ? rowsOf(view) : [],
  );
  if (reply?.headline) {
    const named = namedIn(reply.headline, candidates);
    if (named) return named;
  }
  for (const view of answer)
    if (picksOf(view) && choosing(view)) {
      const marked = view.items.find((item) => item.recommended);
      if (marked) return marked;
    }
  return null;
}

/** Things in an order with the winner first, the rest as they stood. */
function winnerFirst<T>(items: readonly T[], isWinner: (item: T) => boolean): T[] {
  const at = items.findIndex(isWinner);
  return at > 0 ? [items[at]!, ...items.slice(0, at), ...items.slice(at + 1)] : [...items];
}

const columnLabel = (column: SheetColumn) =>
  column.unit && column.kind !== "money" ? `${column.label} (${column.unit})` : column.label;

/** A sheet's columns folded into the picks that name the same things, as facts they lack. */
function foldSheetIntoPicks(picks: PicksView, sheet: SheetView): PicksView {
  return {
    ...picks,
    items: picks.items.map((item) => {
      const row = sheet.rows.find((entry) => same(item, { name: entry.cells[0] ?? "" }));
      if (!row) return item;
      let rating = item.rating;
      let price = item.price;
      const facts = [...item.facts];
      sheet.columns.forEach((column, index) => {
        const text = (row.cells[index] ?? "").trim();
        if (!index || !text) return;
        if (column.kind === "rating") {
          rating ??= parseRating(text) ?? undefined;
          return;
        }
        if (column.kind === "money") {
          price ??= { display: figure(column, text) };
          return;
        }
        const label = columnLabel(column);
        const known = new Set([key(label), key(column.label)]);
        if (facts.some((fact) => known.has(key(fact.label)))) return;
        facts.push({
          label,
          value: numeric(column) ? figure(column, text) : text,
          kind:
            column.kind === "yes_no" && /^(yes|no|partial)$/iu.test(text)
              ? (text.toLowerCase() as "yes")
              : "text",
        });
      });
      return { ...item, facts, ...(rating ? { rating } : {}), ...(price ? { price } : {}) };
    }),
  };
}

/** Picks folded into the sheet that compares the same things: their pictures, prices and ratings. */
function foldPicksIntoSheet(sheet: SheetView, picks: PicksView): SheetView {
  const find = (row: SheetRow) =>
    picks.items.find((item) => same(item, { name: row.cells[0] ?? "" }));
  const extra = picks.items.filter(
    (item) => !sheet.rows.some((row) => same(item, { name: row.cells[0] ?? "" })),
  );
  const priced =
    picks.items.some((item) => item.price) && !sheet.columns.some((c) => c.kind === "money");
  const rated =
    picks.items.some((item) => item.rating) && !sheet.columns.some((c) => c.kind === "rating");
  const currencies = new Set(
    picks.items.flatMap((item) => (item.price?.currency ? [item.price.currency] : [])),
  );
  const exact =
    currencies.size === 1 &&
    picks.items.every((item) => !item.price || item.price.amount !== undefined);
  const columns: SheetColumn[] = [
    ...sheet.columns,
    ...(priced
      ? [
          exact
            ? ({
                label: "Price",
                kind: "money",
                currency: [...currencies][0]!,
                best: "min",
              } as const)
            : ({ label: "Price", kind: "text" } as const),
        ]
      : []),
    ...(rated ? [{ label: "Rating", kind: "rating", best: "max" } as const] : []),
  ];
  const tail = (item: PickView | undefined) => [
    ...(priced
      ? [item?.price ? (exact ? String(item.price.amount) : item.price.display) : ""]
      : []),
    ...(rated ? [item?.rating ? ratingCell(item.rating) : ""] : []),
  ];
  const rows: SheetRow[] = [
    ...sheet.rows.map((row) => {
      const item = find(row);
      const picture = row.entity?.picture ?? item?.picture;
      return {
        ...row,
        cells: [...row.cells, ...tail(item)],
        ...(picture || row.entity?.logo
          ? { entity: { ...row.entity, ...(picture ? { picture } : {}) } }
          : {}),
        ...(item?.candidate && !row.candidate ? { candidate: item.candidate } : {}),
      };
    }),
    ...extra.map((item) => ({
      cells: [item.name, ...sheet.columns.slice(1).map(() => ""), ...tail(item)],
      entity: {
        ...(item.picture ? { picture: item.picture } : {}),
        ...(item.logo ? { logo: item.logo } : {}),
      },
      ...(item.sources ? { sources: item.sources } : {}),
      ...(item.candidate ? { candidate: item.candidate } : {}),
    })),
  ];
  return { ...sheet, columns, rows };
}

const ratingCell = (rating: NonNullable<PickView["rating"]>) =>
  `${rating.value}/${rating.max}${rating.count ? ` (${rating.count})` : ""}`;

/** Whether two sets compare mostly the same things. */
function overlap(a: readonly Candidate[], b: readonly Candidate[]): boolean {
  const shared = a.filter((one) => b.some((other) => same(one, other))).length;
  return shared >= 2 || (shared >= 1 && shared * 2 >= Math.min(a.length, b.length));
}

/** A text cell that leads with a figure in a unit: "1,792 GB/s" reads as 1792 in GB/s. */
const MEASURE = /^\s*(\d{1,3}(?:,\d{3})+|\d+(?:\.\d+)?)\s*([\p{L}%]+(?:\/\p{L}+)?)/u;

function measured(text: string): { value: number; unit: string; shown: string } | null {
  const found = MEASURE.exec(text);
  return found
    ? {
        value: Number(found[1]!.replace(/,/gu, "")),
        unit: found[2]!.toLowerCase(),
        shown: found[0].trim(),
      }
    : null;
}

/** A column's figures, row by row: a number column's numbers, a text column's when every one is in one unit. */
function figures(
  sheet: SheetView,
  index: number,
): ({ value: number; shown: string } | null)[] | null {
  const column = sheet.columns[index]!;
  if (numeric(column)) {
    if (column.kind === "percent") return null;
    return sheet.rows.map((row) => {
      const text = row.cells[index] ?? "";
      const value = cellOrder(column, text);
      return typeof value === "number" ? { value, shown: figure(column, text) } : null;
    });
  }
  if (column.kind !== "text") return null;
  const cells = sheet.rows.map((row) => (row.cells[index] ?? "").trim());
  const read = cells.map((text) => (text ? measured(text) : null));
  if (cells.some((text, at) => text && !read[at])) return null;
  const units = new Set(read.flatMap((entry) => (entry ? [entry.unit] : [])));
  return units.size === 1 ? read : null;
}

/** The column a sheet's chart draws: the one it marks best, else a number column, else the most varied. */
export function chartColumn(sheet: SheetView): number | undefined {
  if (sheet.rows.length < 3) return undefined;
  let chosen: { index: number; rank: number; spread: number } | undefined;
  sheet.columns.forEach((column, index) => {
    if (!index) return;
    const values = (figures(sheet, index) ?? []).flatMap((entry) => (entry ? [entry.value] : []));
    const spread = new Set(values).size;
    if (values.length < 3 || spread < 2 || values.some((value) => value < 0)) return;
    const rank = (column.best ? 2 : 0) + (numeric(column) ? 1 : 0);
    if (!chosen || rank > chosen.rank || (rank === chosen.rank && spread > chosen.spread))
      chosen = { index, rank, spread };
  });
  return chosen?.index;
}

export type ChartBars = {
  label: string;
  entries: { name: string; value: number; display: string; pick: boolean }[];
};

/** The sheet's chart column as bars, one per row it has a figure for, the pick lit. */
export function sheetBars(sheet: SheetView): ChartBars | null {
  const at = sheet.chart;
  const column = at === undefined ? undefined : sheet.columns[at];
  if (at === undefined || !column) return null;
  const read = figures(sheet, at) ?? [];
  const entries = sheet.rows.flatMap((row, index) => {
    const entry = read[index];
    return entry
      ? [
          {
            name: row.cells[0] ?? "",
            value: entry.value,
            display: entry.shown,
            pick: sheet.pick === index,
          },
        ]
      : [];
  });
  return entries.length >= 3 ? { label: columnLabel(column), entries } : null;
}

/** The run's own comparison, as Rust recorded it: its candidates by id and the one it recommends. */
export type AnswerContract = {
  recommended: string | null;
  candidates: readonly { id: string; name: string; url?: string }[];
};

const pageKey = (url: string | undefined) => {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    return `${parsed.hostname.replace(/^www\./u, "")}${parsed.pathname.replace(/\/$/u, "")}`;
  } catch {
    return "";
  }
};

/** The contract's candidate a thing stands for: the same page, else the same name. */
function candidateOf(contract: AnswerContract, name: string, url?: string): string | undefined {
  const page = pageKey(url);
  return (
    (page ? contract.candidates.find((entry) => pageKey(entry.url) === page) : undefined) ??
    contract.candidates.find((entry) => key(entry.name) === key(name))
  )?.id;
}

/** Each pick and row named by the contract's candidate id, where it names one. */
function tagged<T extends Shown>(objects: readonly T[], contract: AnswerContract): T[] {
  return objects.map((object) => {
    const view = object.view;
    if (picksOf(view))
      return {
        ...object,
        view: {
          ...view,
          items: view.items.map((item) => {
            const id = item.candidate ?? candidateOf(contract, item.name, item.url);
            return id ? { ...item, candidate: id } : item;
          }),
        },
      };
    if (sheetOf(view))
      return {
        ...object,
        view: {
          ...view,
          rows: view.rows.map((row) => {
            const id = row.candidate ?? candidateOf(contract, row.cells[0] ?? "");
            return id ? { ...row, candidate: id } : row;
          }),
        },
      };
    return object;
  });
}

/**
 * A run's objects composed as one answer: one recommended thing, first and
 * marked the same in every object; one comparison where a set and a table
 * compare the same things (the other folded into it, nothing lost); money in
 * the run's currency; a chart where three or more things compare on a number.
 * A run that recorded its comparison names the winner by candidate id, or
 * none; an older run's is read from its answer.
 */
export function composeAnswer<T extends Shown>(
  reply: ReplyView | undefined,
  given: readonly T[],
  contract?: AnswerContract,
): T[] {
  const objects = contract ? tagged(given, contract) : given;
  const chosen = contract?.recommended
    ? contract.candidates.find((entry) => entry.id === contract.recommended)
    : undefined;
  const winner: Candidate | null = contract
    ? chosen
      ? { name: chosen.name, candidate: chosen.id }
      : null
    : answerWinner(reply, objects);
  const wins = (candidate: Candidate) => !!winner && same(candidate, winner);
  const answer = objects.filter((object) => !object.part);
  const currencies = new Set(
    answer.flatMap((object) =>
      picksOf(object.view)
        ? object.view.items.flatMap((item) => (item.price?.currency ? [item.price.currency] : []))
        : [],
    ),
  );
  const currency = currencies.size === 1 ? [...currencies][0] : undefined;

  // One comparison: a set and a table over the same things become one.
  const folded = new Set<T>();
  const replaced = new Map<T, T>();
  for (const sheetObject of answer) {
    if (!sheetOf(sheetObject.view) || folded.has(sheetObject)) continue;
    for (const picksObject of answer) {
      const picks = picksObject.view;
      if (!picksOf(picks) || !choosing(picks) || folded.has(picksObject)) continue;
      const sheet = (replaced.get(sheetObject)?.view ?? sheetObject.view) as SheetView;
      const rows = rowsOf(sheet);
      if (!overlap(rows, picks.items)) continue;
      if (rows.every((row) => picks.items.some((item) => same(item, row)))) {
        replaced.set(picksObject, { ...picksObject, view: foldSheetIntoPicks(picks, sheet) });
        folded.add(sheetObject);
        break;
      }
      replaced.set(sheetObject, { ...sheetObject, view: foldPicksIntoSheet(sheet, picks) });
      folded.add(picksObject);
    }
  }
  const plotted = answer.some((object) => object.view.kind === "plot");
  return objects.flatMap((object) => {
    if (folded.has(object)) return [];
    const shown = replaced.get(object) ?? object;
    const view = shown.view;
    if (picksOf(view)) {
      const items = winnerFirst(
        view.items.map((item) => ({ ...item, recommended: wins(item) })),
        (item) => item.recommended,
      );
      const prices = items.filter(
        (item) => item.price?.amount !== undefined && item.price.currency,
      );
      const chart =
        !object.part &&
        !plotted &&
        choosing(view) &&
        prices.length >= 3 &&
        new Set(prices.map((item) => item.price!.currency)).size === 1;
      return [{ ...shown, view: { ...view, items, ...(chart ? { chart: true } : {}) } }];
    }
    if (sheetOf(view)) {
      const rows = winnerFirst(view.rows, (row) =>
        wins({ name: row.cells[0] ?? "", ...(row.candidate ? { candidate: row.candidate } : {}) }),
      );
      const pick =
        winner &&
        rows[0] &&
        wins({
          name: rows[0].cells[0] ?? "",
          ...(rows[0].candidate ? { candidate: rows[0].candidate } : {}),
        })
          ? 0
          : undefined;
      const columns = view.columns.map((column) =>
        column.kind === "money" && !column.currency && currency ? { ...column, currency } : column,
      );
      const sheet: SheetView = { ...view, columns, rows, ...(pick === 0 ? { pick } : {}) };
      const chart = !object.part && !plotted ? chartColumn(sheet) : undefined;
      return [{ ...shown, view: { ...sheet, ...(chart !== undefined ? { chart } : {}) } }];
    }
    return [shown];
  });
}
