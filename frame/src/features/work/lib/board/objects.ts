import { pictureUrl, recordMediaUrl } from "$domain/resources";
import type { WorkArtifactV1, WorkExecutionFact } from "$shared/ipc/bindings";
import type { CellView, DocumentNodeView, EvidenceReference } from "$shared/ui/data/Artifact";
import { styleSpec, type ChartSpec } from "$shared/ui/data/Chart";
import { workChartSpec } from "$shared/ui/data/Artifact/work-chart";
import { mediaUrl } from "$domain/resources";
import { artifactEvidence, diagramContent } from "../project-work";
import { resultChanges } from "./result-changes";
import { plain } from "./text";
import { siteKey, siteName } from "../run/site";
import { leadRun } from "../agent-steps";
import { pickCandidates } from "../link-media";
import { partialEnding } from "../run/ending";
import { composeAnswer, ownPicture, sharedPictures, type AnswerContract } from "$features/objects";
import type {
  Block,
  Board,
  Emphasis,
  Entity,
  EntityFacet,
  ListView,
  ObjectView,
  PickView,
  PicksView,
  Picture,
  PlanStepView,
  ReplyView,
  SheetColumn,
  SheetView,
} from "./types";

/**
 * One object of a run as the canvas places it: its view, the legacy block that
 * draws it until its object renderer exists, the part it belongs to, and the
 * earlier object it stands in for.
 */
export type RunObject = {
  id: string;
  view: ObjectView;
  /** The legacy block it was, for the group it stands in. */
  block?: Block;
  emphasis: Emphasis;
  /** The lead part that made it: it sits at the end of that part's row. */
  part?: string;
  /** Its own name, kept for its opened view where the canvas leaves it unsaid. */
  name?: string;
};

const NEW_KINDS = new Set([
  "reply",
  "picks",
  "plan",
  "list",
  "sheet",
  "plot",
  "diff",
  "draft",
  "media",
  "project",
  "subject",
]);
/** Whether an artifact is one of the lead's objects rather than a legacy result. */
export const leadObject = (artifact: WorkArtifactV1, execution: WorkExecutionFact) =>
  NEW_KINDS.has(artifact.data.kind) || (artifact.data.kind === "diagram" && leadRun(execution));

/**
 * Whether an artifact stands on the canvas. A lead run shows only what its
 * Publish steps made; what its reads made are source records, drawn in their
 * part's fold and sources. The earlier runtime showed every result.
 */
export function onCanvas(artifact: WorkArtifactV1, execution: WorkExecutionFact): boolean {
  if (!leadRun(execution)) return true;
  return (execution.steps ?? []).some(
    (step) => step.kind.kind === "publish" && !!step.artifacts?.includes(artifact.id),
  );
}

const REPLY = { text: 480, point: 110, points: 5, figures: 4, why: 120 } as const;

/** Text cut at the last sentence, or word, that fits; never mid-word. */
function within(text: string, max: number): string {
  const clean = text.replace(/\s+/gu, " ").trim();
  if (clean.length <= max) return clean;
  const cut = clean.slice(0, max);
  const sentence = Math.max(cut.lastIndexOf(". "), cut.lastIndexOf("! "), cut.lastIndexOf("? "));
  if (sentence > max * 0.5) return cut.slice(0, sentence + 1);
  const word = cut.lastIndexOf(" ");
  return `${cut.slice(0, word > 0 ? word : max).replace(/[,;:]$/u, "")}…`;
}

/** Two phrasings of one title: the same words, whatever the case and punctuation. */
const same = (a: string, b: string) =>
  !!a &&
  a.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "") ===
    b.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

const numberOf = (text: string | null | undefined) => {
  if (text === null || text === undefined || text === "") return undefined;
  const value = Number(text);
  return Number.isFinite(value) ? value : undefined;
};

const hostOf = (url: string | undefined) => {
  if (!url) return undefined;
  try {
    return new URL(url).hostname.replace(/^www\./u, "");
  } catch {
    return undefined;
  }
};

const FACETS: Record<EntityFacet, PicksView["facet"]> = {
  place: "place",
  stay: "stay",
  flight: "flight",
  product: "product",
  person: "person",
  company: "company",
  event: "event",
  repo: "repo",
  pull_request: "repo",
  message: "other",
  job: "job",
};

const TITLE_BREAK = /\s+[-|•·–—]\s+/u;
const lower = (text: string) => text.toLocaleLowerCase();
/** "San Francisco, California": a comma list of names, each one capitalised. */
const PLACE =
  /^(?:\p{Lu}[\p{L}\p{M}.'’]*(?:\s+\p{Lu}[\p{L}\p{M}.'’]*)*)(?:,\s*\p{Lu}[\p{L}\p{M}.'’]*(?:\s+\p{Lu}[\p{L}\p{M}.'’]*)*)*$/u;

/**
 * A page title given as a pick's name, without the tail the page adds: the
 * site's own name ("- Airbnb San Francisco - California") and a place already
 * said elsewhere ("- Flats for Rent in San Francisco, California"). The place
 * it drops can stand as the pick's subtitle; the page keeps its whole title.
 */
export function pickName(
  name: string,
  url: string | undefined,
  context: string,
): { name: string; place?: string } {
  const parts = name.split(TITLE_BREAK);
  if (parts.length < 2) return { name };
  const host = hostOf(url);
  const key = host ? siteKey(host) : "";
  const brand = host ? lower(siteName(host)) : "";
  const names = (part: string) => {
    const words = lower(part);
    return (
      (!!key && words.replace(/[^\p{L}\p{N}]/gu, "").includes(key)) ||
      (!!brand && words.includes(brand))
    );
  };
  const places: string[] = [];
  let kept = parts.length;
  const cut = parts.findIndex((part, index) => index > 0 && names(part));
  if (cut > 0) {
    for (const part of parts.slice(cut)) {
      const rest = brand
        ? part.replace(new RegExp(brand.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&"), "iu"), "").trim()
        : part;
      if (rest && PLACE.test(rest)) places.push(rest);
    }
    kept = cut;
  }
  const said = lower(context);
  while (kept > 1) {
    const place = /(?:^|\s)in\s+(.+)$/u.exec(parts[kept - 1] ?? "")?.[1] ?? parts[kept - 1] ?? "";
    const first = place.split(",")[0]?.trim() ?? "";
    const others = lower(parts.slice(0, kept - 1).join(" "));
    if (
      !PLACE.test(place) ||
      !first ||
      !(said.includes(lower(first)) || others.includes(lower(first)))
    )
      break;
    places.unshift(place);
    kept -= 1;
  }
  if (kept === parts.length) return { name };
  const seen = new Set<string>();
  const place = places
    .flatMap((text) => text.split(",").map((part) => part.trim()))
    .filter((part) => part && !seen.has(lower(part)) && seen.add(lower(part)))
    .join(", ");
  return { name: parts.slice(0, kept).join(" - "), ...(place ? { place } : {}) };
}

function pickOf(entity: Entity, context: string): PickView {
  const src = entity.image ? pictureUrl(entity.image) : null;
  const labelled = entity.facts.filter((fact) => fact.label.trim());
  const said = entity.facts.find((fact) => !fact.label.trim());
  const logo = hostOf(entity.homepage);
  const named = pickName(entity.name, entity.homepage, context);
  return {
    ...(entity.element ? { element: entity.element } : {}),
    name: named.name,
    ...(entity.descriptor
      ? { subtitle: entity.descriptor }
      : named.place
        ? { subtitle: named.place }
        : {}),
    ...(src ? { picture: { src } } : logo ? { logo } : {}),
    ...(entity.homepage ? { url: entity.homepage } : {}),
    ...(entity.price ? { price: { display: entity.price } } : {}),
    facts: labelled.slice(0, 4).map((fact) => ({
      label: fact.label,
      value: fact.value,
      kind: "text" as const,
      ...(fact.sources ? { sources: fact.sources } : {}),
    })),
    ...(said ? { why: within(said.value, REPLY.why) } : {}),
    tags: [],
    recommended: false,
    ...(entity.chosen ? { chosen: true } : {}),
    ...(entity.time ? { when: entity.time } : {}),
    ...(entity.sources?.length ? { sources: entity.sources } : {}),
  };
}

const COLUMN_KIND: Record<string, SheetColumn["kind"]> = {
  text: "text",
  long: "text",
  number: "number",
  money: "money",
  date: "date",
  link: "link",
};

/** What the rest of a set says, where a name's trailing place may already stand. */
const othersText = (
  items: readonly { name: string; descriptor?: string | null }[],
  index: number,
  title?: string,
) =>
  [
    title ?? "",
    ...items.filter((_, at) => at !== index).map((item) => `${item.name} ${item.descriptor ?? ""}`),
  ].join(" ");

/** A legacy block as the object it is now: an answer's prose is never one (it is the reply). */
function legacyView(block: Block, board: Board): ObjectView | null {
  const base = {
    id: block.id,
    ...(block.title ? { title: block.title } : {}),
    ...(block.state === "pending" ? { state: "pending" as const } : {}),
    sources: board.sources,
  };
  switch (block.kind) {
    case "gallery":
      return {
        ...base,
        kind: "picks",
        facet: FACETS[block.facet],
        items: block.entities.map((entity, index) =>
          pickOf(entity, othersText(block.entities, index, block.title)),
        ),
      };
    case "entity":
      return {
        ...base,
        kind: "picks",
        facet: FACETS[block.entity.facet],
        items: [pickOf(block.entity, block.title ?? "")],
      };
    case "comparison": {
      const content = block.content;
      if (content.kind === "matrix")
        return filledSheet({
          ...base,
          kind: "sheet",
          columns: [
            { label: "", kind: "entity" },
            ...content.criteria.map((criterion) => ({
              label: criterion.name,
              kind:
                criterion.kind === "rating"
                  ? ("rating" as const)
                  : criterion.kind === "presence"
                    ? ("yes_no" as const)
                    : ("text" as const),
              ...(criterion.unit ? { unit: criterion.unit } : {}),
            })),
          ],
          rows: content.subjects.map((subject, row) => {
            const logo = hostOf(subject.homepage);
            return {
              cells: [
                pickName(
                  subject.name,
                  subject.homepage,
                  othersText(content.subjects, row, block.title),
                ).name,
                ...content.criteria.map((criterion, column) =>
                  cellText(content.cells[row]?.[column]?.value, criterion.scaleMax),
                ),
              ],
              ...(logo ? { entity: { logo } } : {}),
            };
          }),
        });
      return filledSheet({
        ...base,
        kind: "sheet",
        columns: [
          { label: "", kind: "text" },
          ...content.criteria.map((label) => ({ label, kind: "text" as const })),
        ],
        rows: content.alternatives.map((alternative) => ({
          cells: [alternative.name, ...alternative.values],
        })),
      });
    }
    case "table":
      return filledSheet({
        ...base,
        kind: "sheet",
        columns: block.columns.map((column) => ({
          label: column.label,
          kind: COLUMN_KIND[column.type] ?? "text",
        })),
        rows: block.rows.map((cells) => ({ cells: [...cells] })),
      });
    case "chart":
      return {
        ...base,
        kind: "plot",
        spec: {
          ...workChartSpec({
            xLabel: block.chart.xLabel,
            yLabel: block.chart.yLabel,
            series: block.chart.series,
          }),
          ...(block.headline ? { headline: block.headline } : {}),
        },
      };
    case "timeline":
      return {
        ...base,
        kind: "plan",
        checkable: false,
        steps: block.stops.map((stop): PlanStepView => ({
          ...(stop.when ? { when: stop.when } : {}),
          title: stop.title,
          ...(stop.detail ? { detail: stop.detail } : {}),
          kind: "event",
        })),
      };
    case "checklist":
      return {
        ...base,
        kind: "plan",
        checkable: true,
        steps: block.items.map((item) => ({
          title: item.text,
          kind: "task" as const,
          ...(item.completed ? { done: true } : {}),
        })),
      };
    case "diagram":
      return { ...base, kind: "diagram", diagram: block.diagram };
    case "code":
      return {
        ...base,
        kind: "code",
        language: block.language,
        text: block.text,
        notes: block.notes,
      };
    case "document":
      return { ...base, kind: "document", content: block.content };
    default:
      return null;
  }
}

type Cell = CellView["value"] | undefined;
/** A legacy matrix cell as a sheet's typed cell reads it. */
function cellText(value: Cell, scale?: number): string {
  if (!value) return "";
  switch (value.kind) {
    case "text":
      return value.text;
    case "measurement":
      return value.value;
    case "money":
      return `${value.amount} ${value.currency}`.trim();
    case "rating":
      return `${value.value}/${scale ?? 5}`;
    case "presence":
      return value.present ? "yes" : "no";
    case "unknown":
      return "";
  }
}

/**
 * A legacy run's reply: its title as the headline, the answer's lead as the
 * text, its first short list as points, stats as figures; the rest of the
 * answer reads in the opened view. Never a Markdown wall on the canvas.
 */
function legacyReply(id: string, board: Board, live: boolean, pending: string): ReplyView | null {
  const prose = board.blocks.filter((block) => block.kind === "prose" && block.state !== "pending");
  const body: DocumentNodeView[] = [
    ...(board.more?.blocks ?? []),
    ...prose.flatMap((block) => (block.kind === "prose" ? block.blocks : [])),
  ];
  const paragraphs = body.filter((node) => node.type === "paragraph").map(plain);
  const list = body.find((node) => node.type === "bulletList" || node.type === "orderedList");
  const items = (list?.content ?? []).map((item) => plain(item).trim()).filter(Boolean);
  const points =
    items.length && items.every((item) => item.length <= REPLY.point)
      ? items.slice(0, REPLY.points)
      : [];
  const figures = board.blocks.flatMap((block) =>
    block.kind === "stat"
      ? [{ label: block.label, value: `${block.value}${block.unit ? ` ${block.unit}` : ""}` }]
      : [],
  );
  const callouts = board.blocks.flatMap((block) =>
    block.kind === "callout" ? [within(block.text, REPLY.point)] : [],
  );
  const lead = board.lead || paragraphs[0] || "";
  const headline = board.title || (board.lead ? "" : within(lead, 80));
  const said = (part: string) => same(part, headline);
  const text = within(
    [board.title ? lead : "", ...paragraphs.slice(board.lead ? 0 : 1, 2)]
      .filter((part, index, all) => part && !said(part) && all.indexOf(part) === index)
      .join(" "),
    REPLY.text,
  );
  if (!headline && !text) {
    if (!live) return null;
    return {
      id,
      kind: "reply",
      state: "pending",
      headline: pending,
      text: "",
      figures: [],
      points: [],
      sources: board.sources,
    };
  }
  return {
    id,
    kind: "reply",
    headline: headline || within(text, 80),
    text: headline ? text : "",
    figures: figures.slice(0, REPLY.figures),
    points: [...points, ...callouts].slice(0, REPLY.points),
    ...(body.length ? { more: body } : {}),
    sources: board.sources,
  };
}

/** A lead object from its wire data. */
/** An address as the picture store keys it. */
export function pictureKey(url: string): string {
  try {
    return new URL(url).toString();
  } catch {
    return url;
  }
}

const nameKey = (name: string) =>
  name
    .toLocaleLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();

/** Each thing the run pictured, by its name: the first candidate the canvas admitted for it. */
function namedPictures(
  execution: WorkExecutionFact,
  fetched: ReadonlyMap<string, Picture>,
): Map<string, Picture> {
  const named = new Map<string, Picture>();
  const claims: { name: string; pictures: string[]; page: string | null | undefined }[] = [];
  for (const artifact of execution.artifacts) {
    const data = artifact.data;
    if (data.kind === "comparison_matrix") {
      for (const subject of data.subjects)
        if (!subject.media_attempted)
          claims.push({
            name: subject.name,
            pictures: subject.image_candidates ?? [],
            page: subject.homepage,
          });
    } else if (data.kind === "picks") {
      for (const item of data.items)
        if (!item.media_attempted)
          claims.push({ name: item.name, pictures: item.image_candidates ?? [], page: item.url });
    }
  }
  // A picture stands for a thing only from that thing's own page, and never one two things claim.
  const shared = sharedPictures(claims);
  for (const claim of claims) {
    const picture = claim.pictures
      .filter((candidate) => !shared.has(candidate) && ownPicture(candidate, [claim.page]))
      .map((candidate) => fetched.get(pictureKey(candidate)))
      .find((found) => !!found);
    if (picture && !named.has(nameKey(claim.name))) named.set(nameKey(claim.name), picture);
  }
  return named;
}

const IMAGE = /\.(png|jpe?g|webp|gif|avif)(\?|$)|image|photo|picture/iu;

const blank = (cell: string | undefined) => !cell?.trim() || /^[-–—]$/u.test(cell.trim());

/**
 * A table the agent made keeps only the columns some row fills. With one
 * column left it is no table: its rows read as a list under its title.
 */
export function filledSheet(sheet: SheetView): SheetView | ListView {
  const kept = sheet.columns.flatMap((_, index) =>
    sheet.rows.some((row) => !blank(row.cells[index])) ? [index] : [],
  );
  if (!kept.length || kept.length === sheet.columns.length) return sheet;
  if (kept.length === 1) {
    const { columns: _columns, rows, note: _note, ...base } = sheet;
    return {
      ...base,
      kind: "list",
      style: "reading",
      items: rows.flatMap((row) =>
        blank(row.cells[kept[0]!]) ? [] : [{ title: row.cells[kept[0]!]!.trim() }],
      ),
    };
  }
  return {
    ...sheet,
    columns: kept.map((index) => sheet.columns[index]!),
    rows: sheet.rows.map((row) => ({ ...row, cells: kept.map((index) => row.cells[index] ?? "") })),
  };
}

/**
 * A table of things the run pictured is shown as their cards, each with its
 * photo, price and a few facts, the way a stay or a product reads: never a
 * grid of rows beside a separate stack of the same things' photos.
 */
function pictured(
  base: Omit<PicksView, "kind" | "facet" | "items">,
  data: Extract<WorkArtifactV1["data"], { kind: "sheet" }>,
  named: ReadonlyMap<string, Picture>,
): PicksView | null {
  if (
    !named.size ||
    data.rows.some((row) => row.entity?.media_attempted || row.entity?.record_media) ||
    data.rows.length < 2 ||
    data.rows.length > 8
  )
    return null;
  const name = data.columns.findIndex((column) => column.kind === "text");
  if (name < 0) return null;
  const pictures = data.rows.map((row) => named.get(nameKey(row.cells[name] ?? "")));
  if (pictures.filter(Boolean).length * 2 < data.rows.length) return null;
  const money = data.columns.findIndex((column) => column.kind === "money");
  const link = data.columns.findIndex(
    (column, index) =>
      column.kind === "link" &&
      !IMAGE.test(column.label) &&
      !data.rows.some((row) => IMAGE.test(row.cells[index] ?? "")),
  );
  const facts = data.columns.flatMap((column, index) =>
    index === name || index === money || column.kind === "link" ? [] : [{ column, index }],
  );
  const format = (value: string, currency?: string | null) => {
    const amount = Number(value.replace(/[^0-9.-]/gu, ""));
    if (!value.trim() || !Number.isFinite(amount)) return value;
    return currency
      ? new Intl.NumberFormat(undefined, { style: "currency", currency }).format(amount)
      : amount.toLocaleString();
  };
  return {
    ...base,
    kind: "picks",
    facet: "product",
    items: data.rows.map((row, index): PickView => {
      const at = pictures[index];
      const src = at ? mediaUrl(at.profile, at.digest) : null;
      const price = money >= 0 ? row.cells[money]?.trim() : "";
      const amount = Number(price?.replace(/[^0-9.-]/gu, ""));
      return {
        name: row.cells[name] ?? "",
        ...(src ? { picture: { src } } : {}),
        ...(row.entity?.logo_host ? { logo: row.entity.logo_host } : {}),
        ...(link >= 0 && row.cells[link] ? { url: row.cells[link] } : {}),
        ...(price
          ? {
              price: {
                display: format(price, data.columns[money]?.currency),
                ...(Number.isFinite(amount) ? { amount } : {}),
                ...(data.columns[money]?.currency
                  ? { currency: data.columns[money]!.currency! }
                  : {}),
              },
            }
          : {}),
        facts: facts.slice(0, 3).flatMap(({ column, index: at }) => {
          const value = row.cells[at]?.trim();
          return value
            ? [
                {
                  label: column.label,
                  value: column.kind === "number" ? format(value) : value,
                  kind: "text" as const,
                },
              ]
            : [];
        }),
        tags: [],
        recommended: false,
      };
    }),
  };
}

function leadView(
  id: string,
  artifact: Pick<WorkArtifactV1, "title" | "data"> & Partial<WorkArtifactV1>,
  execution: WorkExecutionFact | null,
  fetched: ReadonlyMap<string, Picture> = new Map(),
  history?: readonly WorkExecutionFact[],
): ObjectView | null {
  const evidence = execution
    ? artifactEvidence(artifact as WorkArtifactV1, execution, history)
    : [];
  const sources: Record<string, EvidenceReference> = Object.fromEntries(
    evidence.map((reference) => [reference.key, reference]),
  );
  const keyOf = (index: number | null | undefined) =>
    index === null || index === undefined ? undefined : evidence[index]?.key;
  const cited = (index: number | null | undefined) => {
    const key = keyOf(index);
    return key ? { sources: [key] } : {};
  };
  const base = { id, ...(artifact.title ? { title: artifact.title } : {}), sources };
  const data =
    execution?.user_artifacts?.find((edit) => edit.artifact === artifact.id)?.edited_data ??
    artifact.data;
  switch (data.kind) {
    case "diagram":
      return { ...base, kind: "diagram", diagram: diagramContent(data) };
    case "reply":
      return {
        ...base,
        kind: "reply",
        headline: data.headline,
        text: data.text,
        figures: (data.figures ?? []).map((figure) => ({
          label: figure.label,
          value: figure.value,
          ...(figure.note ? { note: figure.note } : {}),
        })),
        points: data.points ?? [],
      };
    case "picks": {
      const shared = sharedPictures(
        data.items.map((item) => ({ name: item.name, pictures: pickCandidates(item) })),
      );
      return {
        ...base,
        kind: "picks",
        facet: data.facet,
        items: data.items.map((item): PickView => {
          const amount = numberOf(item.price?.amount);
          const rating = numberOf(item.rating?.value);
          // The first candidate the canvas admitted from the item's own page is its picture;
          // a picture from elsewhere, or one another item claims too, may show something else.
          const pages = [item.url, sources[keyOf(item.source) ?? ""]?.url];
          const admitted = pickCandidates(item)
            .filter((candidate) => !shared.has(candidate) && ownPicture(candidate, pages))
            .map((candidate) => fetched.get(pictureKey(candidate)))
            .find((picture) => !!picture);
          const src = item.record_media
            ? recordMediaUrl(item.record_media)
            : admitted
              ? pictureUrl(admitted)
              : null;
          return {
            name: item.name,
            ...(item.subtitle ? { subtitle: item.subtitle } : {}),
            ...(src
              ? {
                  picture: {
                    src,
                    ...(item.record_media
                      ? { width: item.record_media.width, height: item.record_media.height }
                      : {}),
                  },
                }
              : {}),
            ...(item.logo_host ? { logo: item.logo_host } : {}),
            ...(item.url ? { url: item.url } : {}),
            ...(item.price
              ? {
                  price: {
                    display: item.price.display,
                    ...(amount !== undefined ? { amount } : {}),
                    ...(item.price.currency ? { currency: item.price.currency } : {}),
                    ...(item.price.was ? { was: item.price.was } : {}),
                  },
                }
              : {}),
            facts: (item.facts ?? []).map((fact) => ({ ...fact })),
            ...(rating !== undefined && item.rating
              ? {
                  rating: {
                    value: rating,
                    max: item.rating.max === 10 ? 10 : 5,
                    ...(item.rating.count ? { count: item.rating.count } : {}),
                  },
                }
              : {}),
            ...(item.why ? { why: item.why } : {}),
            tags: item.tags ?? [],
            recommended: !!item.recommended,
            ...(item.route
              ? {
                  route: {
                    from: item.route.from,
                    to: item.route.to,
                    ...(item.route.depart ? { depart: item.route.depart } : {}),
                    ...(item.route.arrive ? { arrive: item.route.arrive } : {}),
                    ...(item.route.duration ? { duration: item.route.duration } : {}),
                    stops: item.route.stops,
                    ...(item.route.carrier ? { carrier: item.route.carrier } : {}),
                    ...(item.route.carrier_host ? { carrierHost: item.route.carrier_host } : {}),
                  },
                }
              : {}),
            ...(item.when ? { when: item.when } : {}),
            ...(item.duration ? { duration: item.duration } : {}),
            ...(keyOf(item.source) ? { sources: [keyOf(item.source)!] } : {}),
          };
        }),
      };
    }
    case "plan":
      return {
        ...base,
        kind: "plan",
        checkable: !!data.checkable,
        ...(data.calendar ? { calendar: true } : {}),
        ...(data.total ? { total: { label: data.total.label, value: data.total.value } } : {}),
        steps: data.steps.map((step) => ({
          ...(step.when ? { when: step.when } : {}),
          ...(step.date ? { date: step.date } : {}),
          title: step.title,
          ...(step.detail ? { detail: step.detail } : {}),
          kind: step.kind,
          ...(step.cost ? { cost: step.cost } : {}),
          ...(step.place ? { place: step.place } : {}),
          ...(execution ? pickLink(step.pick, execution) : {}),
        })),
      };
    case "list":
      return {
        ...base,
        kind: "list",
        style: data.style,
        items: data.items.map((item) => ({
          title: item.title,
          ...(item.detail ? { detail: item.detail } : {}),
          ...(item.due ? { due: item.due } : {}),
          ...(item.priority ? { priority: item.priority } : {}),
          ...(item.done ? { done: true } : {}),
          ...(item.from
            ? {
                from: Object.fromEntries(
                  Object.entries(item.from).filter(
                    ([, value]) => value !== null && value !== undefined,
                  ),
                ),
              }
            : {}),
        })),
      };
    case "sheet": {
      const shown = pictured(base, data, execution ? namedPictures(execution, fetched) : new Map());
      if (shown) return shown;
      const sheet: SheetView = {
        ...base,
        kind: "sheet",
        columns: data.columns.map((column) => ({
          label: column.label,
          kind: column.kind,
          ...(column.unit ? { unit: column.unit } : {}),
          ...(column.currency ? { currency: column.currency } : {}),
          ...(column.best ? { best: column.best } : {}),
        })),
        rows: data.rows.map((row) => {
          const media = row.entity?.record_media;
          const src = media ? recordMediaUrl(media) : null;
          const entity = {
            ...(row.entity?.logo_host ? { logo: row.entity.logo_host } : {}),
            ...(src && media ? { picture: { src, width: media.width, height: media.height } } : {}),
          };
          return {
            cells: row.cells,
            ...(Object.keys(entity).length ? { entity } : {}),
            ...cited(row.source),
          };
        }),
        ...(data.note ? { note: data.note } : {}),
      };
      // The person's own table keeps the columns they have yet to fill.
      return execution ? filledSheet(sheet) : sheet;
    }
    case "plot": {
      const spec: ChartSpec = {
        ...styleSpec(data.style),
        series: data.series.map((series) => ({
          name: series.name,
          points: series.points.map((point) => {
            const y = numberOf(point.y) ?? null;
            const y2 = numberOf(point.y2);
            return { x: point.x, y, ...(y2 !== undefined ? { y2 } : {}) };
          }),
        })),
        x: { ...(data.x.label ? { label: data.x.label } : {}), kind: data.x.kind },
        y: {
          ...(data.y.label ? { label: data.y.label } : {}),
          ...(data.y.unit ? { unit: data.y.unit } : {}),
          format: data.y.format,
          ...(data.y.currency ? { currency: data.y.currency } : {}),
        },
        basis: data.basis,
        ...(data.knowledge ? { knowledge: true } : {}),
        ...(data.headline
          ? { headline: { label: data.headline.label, value: data.headline.value } }
          : {}),
      };
      return { ...base, kind: "plot", spec };
    }
    case "diff":
      return {
        ...base,
        kind: "diff",
        path: data.path,
        language: data.language,
        summary: data.summary,
        hunks: data.hunks.map((hunk) => ({
          oldStart: hunk.old_start,
          newStart: hunk.new_start,
          lines: hunk.lines.map((line) => ({ op: line.op, text: line.text })),
        })),
      };
    case "draft":
      return {
        ...base,
        kind: "draft",
        destination: data.destination,
        ...(data.to ? { to: data.to } : {}),
        ...(data.subject ? { subject: data.subject } : {}),
        body: data.body,
        ...(data.target_url ? { targetUrl: data.target_url } : {}),
        send: "draft",
      };
    case "media":
      return {
        ...base,
        kind: "media",
        media: data.medium,
        url: data.url,
        ...(data.provider ? { provider: data.provider } : {}),
        ...(data.poster ? { poster: { src: data.poster } } : {}),
        ...(data.duration ? { duration: data.duration } : {}),
        ...(data.start_secs !== null && data.start_secs !== undefined
          ? { startSecs: data.start_secs }
          : {}),
      };
    case "project":
      return {
        ...base,
        kind: "project",
        name: data.name,
        summary: data.summary,
        root: data.root,
        stack: (data.stack ?? []).map((item) => ({
          name: item.name,
          ...(item.host ? { host: item.host } : {}),
          ...(item.version ? { version: item.version } : {}),
          ...(item.role ? { role: item.role } : {}),
        })),
        tree: projectTree(data.tree),
        ...(data.more ? { more: data.more } : {}),
        scripts: (data.scripts ?? []).map((script) => ({
          name: script.name,
          command: script.command,
          ...(script.source ? { source: script.source } : {}),
        })),
        ...(data.git
          ? {
              git: {
                ...(data.git.branch ? { branch: data.git.branch } : {}),
                changed: data.git.changed,
                ...(data.git.ahead ? { ahead: data.git.ahead } : {}),
                ...(data.git.behind ? { behind: data.git.behind } : {}),
              },
            }
          : {}),
      };
    case "subject":
      return {
        ...base,
        kind: "subject",
        noun: data.noun,
        ...(data.reference ? { reference: data.reference } : {}),
        heading: data.title,
        ...(data.state ? { status: { label: data.state.label, tone: data.state.tone } } : {}),
        people: (data.people ?? []).map((person) => ({ role: person.label, name: person.value })),
        facts: (data.facts ?? []).map((fact) => ({ label: fact.label, value: fact.value })),
        labels: data.labels ?? [],
        ...(data.summary ? { summary: data.summary } : {}),
        url: data.url,
      };
    default:
      return null;
  }
}

type WireEntry = { path: string; kind: "folder" | "file"; more?: number | null };
type Entry = { name: string; folder: boolean; children?: Entry[]; more?: number };
/** A project's entries, listed parents before children by path, as a tree. */
function projectTree(entries: readonly WireEntry[]): Entry[] {
  const root: Entry[] = [];
  const byPath = new Map<string, Entry>();
  for (const entry of entries) {
    const path = entry.path.replace(/^\/+|\/+$/gu, "");
    if (!path) continue;
    const at = path.lastIndexOf("/");
    const node: Entry = {
      name: path.slice(at + 1),
      folder: entry.kind === "folder",
      ...(entry.more ? { more: entry.more } : {}),
    };
    byPath.set(path, node);
    const parent = at > 0 ? byPath.get(path.slice(0, at)) : undefined;
    if (parent) (parent.children ??= []).push(node);
    else root.push(node);
  }
  return root;
}

/** A plan step's pick, drawn as a small thumbnail beside it. */
function pickLink(
  pick: { artifact: string; index: number } | null | undefined,
  execution: WorkExecutionFact,
): { pick?: PlanStepView["pick"] } {
  if (!pick) return {};
  const artifact = execution.artifacts.find((entry) => entry.id === pick.artifact);
  const item = artifact?.data.kind === "picks" ? artifact.data.items[pick.index] : undefined;
  return item
    ? { pick: { name: item.name, ...(item.logo_host ? { logo: item.logo_host } : {}) } }
    : {};
}

export type ObjectsInput = {
  board: Board;
  /** The head's id: the reply stands there. */
  head: string;
  live: boolean;
  pending: string;
  /** Pictures the canvas admitted from the web, by the address they came from. */
  fetched?: ReadonlyMap<string, Picture>;
  /** Lead objects placed on the canvas, by element, newest version resolved. */
  history?: readonly WorkExecutionFact[];
  lead: readonly {
    element: string;
    artifact: WorkArtifactV1;
    execution: WorkExecutionFact;
    updated?: string;
    previous?: WorkArtifactV1["data"];
  }[];
};

const HERO = new Set(["diagram", "picks", "sheet", "plan", "project"]);

/**
 * A run's objects: the reply that heads its result, then everything else it
 * made, legacy blocks turned into the objects they are now.
 */
/** The person's own object, drawn by the renderer the agent's objects use; it cites nothing. */
export function ownedView(
  id: string,
  title: string,
  data: WorkArtifactV1["data"],
): ObjectView | null {
  return leadView(id, { title, data }, null);
}

const said = (cell: string | undefined) => (blank(cell) ? "" : cell!.trim().toLowerCase());

/**
 * Whether every value a table holds stands in another table about the same
 * things: the smaller one is an echo, never a second table on the canvas.
 */
function echoes(small: SheetView, large: SheetView): boolean {
  if (small === large || small.columns[0]?.kind !== "entity") return false;
  const rows = new Map(large.rows.map((row) => [said(row.cells[0]), row]));
  return small.rows.every((row) => {
    const match = rows.get(said(row.cells[0]));
    if (!match) return false;
    const held = new Set(match.cells.slice(1).map(said));
    return row.cells.slice(1).every((cell) => !said(cell) || held.has(said(cell)));
  });
}

/** A run's objects without the tables another of its tables already holds whole. */
function withoutEchoes(objects: RunObject[]): RunObject[] {
  const sheets = objects.flatMap((object) => (object.view.kind === "sheet" ? [object.view] : []));
  if (sheets.length < 2) return objects;
  return objects.filter(
    (object) =>
      object.view.kind !== "sheet" ||
      !sheets.some(
        (other) =>
          other !== object.view &&
          echoes(object.view as SheetView, other) &&
          (!echoes(other, object.view as SheetView) ||
            sheets.indexOf(other) < sheets.indexOf(object.view as SheetView)),
      ),
  );
}

/**
 * The comparison the newest run recorded with what it published: its
 * candidates by id and the one it recommends. An older run recorded none.
 */
function comparisonOf(
  executions: readonly (WorkExecutionFact | undefined)[],
): AnswerContract | undefined {
  for (const execution of [...new Set(executions)].reverse()) {
    const step = (execution?.steps ?? []).findLast(
      (entry) => entry.kind.kind === "publish" && entry.local?.comparison,
    );
    const comparison = step?.local?.comparison;
    if (comparison)
      return {
        recommended: comparison.recommended,
        candidates: comparison.candidates.map((candidate) => ({
          id: candidate.id,
          name: candidate.name,
          url: candidate.url,
        })),
      };
  }
  return undefined;
}

export function runObjects(input: ObjectsInput): { reply?: RunObject; objects: RunObject[] } {
  const objects: RunObject[] = [];
  let reply: RunObject | undefined;
  for (const entry of input.lead) {
    const view = leadView(
      entry.element,
      entry.artifact,
      entry.execution,
      input.fetched,
      input.history,
    );
    if (!view) continue;
    const shown = entry.previous
      ? { ...view, updated: entry.updated, ...resultChanges(view, entry.previous) }
      : view;
    // The reply stands as its own element, so opening it opens what the agent wrote.
    if (shown.kind === "reply" && !reply) {
      let ending = partialEnding(entry.execution);
      // A reply that already closes with the run's own sentence keeps it once.
      if (ending?.said && !ending.replace && shown.text.includes(ending.said)) {
        const { said: _said, ...rest } = ending;
        ending = rest;
      }
      reply = {
        id: entry.element,
        view: ending ? { ...shown, ending } : shown,
        emphasis: "hero",
      };
      continue;
    }
    objects.push({
      id: entry.element,
      view: shown,
      emphasis: HERO.has(shown.kind) ? "hero" : "primary",
      ...(entry.artifact.part ? { part: entry.artifact.part } : {}),
    });
  }
  if (!reply) {
    const answer = input.board.blocks.find(
      (block) => block.kind === "prose" && block.state === "ready" && !block.id.endsWith(":facts"),
    );
    const id = answer?.id ?? input.head;
    const view = legacyReply(id, input.board, input.live, input.pending);
    if (view) reply = { id, view, emphasis: "hero" };
  }
  for (const block of input.board.blocks) {
    if (block.kind === "prose" || block.kind === "stat" || block.kind === "callout") continue;
    const view = legacyView(block, input.board);
    if (!view) continue;
    objects.push({ id: block.id, view, block, emphasis: block.emphasis });
  }
  // The reply says the title once: an object named the same goes without its name.
  const headline = reply?.view.kind === "reply" ? reply.view.headline : "";
  const named = withoutEchoes(objects).map((object) => {
    if (!object.view.title || !same(object.view.title, headline)) return object;
    const { title, ...view } = object.view;
    return { ...object, view: view as ObjectView, name: title };
  });
  const composed = composeAnswer(
    reply?.view.kind === "reply" ? reply.view : undefined,
    named,
    comparisonOf(input.lead.map((entry) => entry.execution)),
  );
  return { ...(reply ? { reply } : {}), objects: composed };
}
