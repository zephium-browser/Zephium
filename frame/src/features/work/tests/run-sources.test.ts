import { expect, test } from "vitest";
import type { WorkExecutionFact } from "$shared/ipc/bindings";
import { runSources } from "../lib/run/sources";
import { runLight } from "../lib/run/light";
import { recordMediaUrl } from "$domain/resources";
import { RUN, placeRun } from "../lib/run/layout";
import { PART, partSize, stackSize } from "../lib/run/part-size";
import { projection } from "./environment-fixtures";

function run(patch: Partial<WorkExecutionFact>): WorkExecutionFact {
  return { ...structuredClone(projection.executions[0]!), artifacts: [], steps: [], ...patch };
}
const citation = (url: string, title: string) => ({ url, title, start_index: 0, end_index: 1 });
const searched = (id: string, citations: ReturnType<typeof citation>[]) =>
  ({
    id,
    node: "node",
    attempt: "attempt",
    evidence: { version: 1, provider: "open_ai", model: "m", answer: "", citations },
  }) as unknown as NonNullable<WorkExecutionFact["provider_evidence"]>[number];

test("Sources lead with what the objects cite, then what was read, each page once", () => {
  const execution = run({
    provider_evidence: [
      searched("ex1", [
        citation("https://aws.amazon.com/lambda/pricing/", "Lambda pricing"),
        citation("https://vercel.com/pricing", "Vercel pricing"),
      ]),
    ],
    steps: [
      {
        id: "s1",
        turn: 1,
        kind: { kind: "search", query: "q" },
        status: "succeeded",
        evidence: "ex1",
      },
      {
        id: "r1",
        turn: 1,
        kind: { kind: "read", url: "http://vercel.com/pricing" },
        status: "succeeded",
        local: { page_title: "Vercel pricing" },
      },
      {
        id: "r2",
        turn: 1,
        kind: { kind: "read", url: "https://docs.hetzner.com/cloud/" },
        status: "failed",
        note: "The browser was not ready for this page",
      },
    ] as WorkExecutionFact["steps"],
    artifacts: [
      {
        ...structuredClone(projection.executions[0]!.artifacts[0]!),
        evidence: [{ extraction_id: "ex1", source_id: 2 }],
      },
    ],
  });
  const sources = runSources([execution]);
  expect(sources.rows.map((row) => row.title)).toEqual(["Vercel pricing", "Lambda pricing"]);
  // What the run used is marked; a search result it only looked at is not.
  expect(sources.rows.map((row) => !!row.used)).toEqual([true, false]);
  expect(sources.rows[0]!.host).toBe("vercel.com");
  expect(sources.unread).toEqual([
    expect.objectContaining({
      host: "docs.hetzner.com",
      note: "The browser was not ready for this page",
    }),
  ]);
});

test("a part's pages stand as one stack of windows, the same while it works and once it is done", () => {
  const stack = stackSize(3);
  expect(stack).toEqual({ width: PART.window + 2 * PART.behindX, height: 238 + 2 * PART.behindY });
  expect(partSize({ kind: "pages", count: 3, framed: true }).height).toBe(stack.height);
  expect(partSize({ kind: "pages", count: 3, framed: false }).height).toBe(
    stackSize(3, false).height,
  );
  expect(stackSize(3, false).height).toBe(PART.compact + 2 * PART.behindY);
  // A name that runs to more lines than its row makes the row taller, never overlapping the next.
  expect(partSize({ kind: "label" }, 120).height).toBe(120);
});

test("a run's Sources stand under its result, and the result waits past a gutter for the lines", () => {
  const place = placeRun(0, {
    request: { id: "request", width: RUN.request, height: 80 },
    rows: [{ part: { id: "part", width: 504, height: 258 }, found: [], feeds: true }],
    head: { id: "head", width: 640, height: 120 },
    board: { width: 640, height: 0, at: {} },
    sources: { id: "sources", width: 560, height: 200 },
  });
  const part = place.rects["part"]!;
  expect(place.corner.x - (part.x + part.width)).toBeGreaterThanOrEqual(RUN.feed);
  const sources = place.rects["sources"]!;
  expect(sources.x).toBe(place.corner.x);
  expect(sources.y).toBeGreaterThanOrEqual(place.rects["head"]!.y + 120 + RUN.sources);
  expect(place.extent).toBe(sources.y + sources.height);
});

test("a folded run keeps its request, its newest headline, one picture and its source count", () => {
  const base = structuredClone(projection.executions[0]!.artifacts[0]!);
  const reply = (id: string, headline: string) => ({
    ...base,
    id,
    data: { kind: "reply" as const, headline, text: "Text.", figures: [], points: [] },
  });
  const execution = run({
    status: "completed",
    spec: { ...projection.executions[0]!.spec, request: "Compare the RTX 5090 for local AI" },
    steps: [
      {
        id: "r1",
        turn: 1,
        kind: { kind: "read", url: "https://www.nvidia.com/rtx-5090/" },
        status: "succeeded",
        local: { page_title: "RTX 5090" },
      },
    ] as WorkExecutionFact["steps"],
    artifacts: [reply("a1", "The 4090 fits"), reply("a2", "The 5090 fits 32B models")],
  });
  const pages = [
    {
      execution: execution.id,
      attempt: "at1",
      step: "r1",
      url: "https://www.nvidia.com/rtx-5090/",
      live: false,
      frame: { generation: 2, width: 1280, height: 800 },
    },
  ];
  const light = runLight(execution, pages);
  expect(light).toMatchObject({
    request: "Compare the RTX 5090 for local AI",
    headline: "The 5090 fits 32B models",
    sources: 1,
    settled: true,
  });
  expect(light.picture).toContain("frame/at1/r1/2");
  // While nothing is answered, the fold says only what was asked.
  expect(runLight(run({ status: "running" })).headline).toBeNull();
});

test("a folded run's picture is the recommended thing's, else a compared one's, else any page it framed", () => {
  const base = structuredClone(projection.executions[0]!.artifacts[0]!);
  const media = (digest: string) => ({
    profile: "01K7SEEDEDPR0F1E0000000000",
    work: "work",
    execution: "execution",
    attempt: "attempt",
    step: "step",
    extraction: "extraction",
    record: 0,
    source: "a".repeat(64),
    digest: digest.repeat(64),
    width: 240,
    height: 180,
    origin: "public_fetch" as const,
  });
  const picks = (items: { name: string; digest?: string; recommended?: boolean }[]) => ({
    ...base,
    id: "picks",
    data: {
      kind: "picks" as const,
      facet: "product" as const,
      items: items.map(({ name, digest, recommended }) => ({
        name,
        ...(digest ? { record_media: media(digest) } : {}),
        ...(recommended ? { recommended } : {}),
      })),
    },
  });
  const best = runLight(
    run({
      artifacts: [
        picks([
          { name: "Samsung T9", digest: "c" },
          { name: "OWC Express 1M2", digest: "d", recommended: true },
        ]),
      ] as WorkExecutionFact["artifacts"],
    }),
  );
  expect(best.picture).toBe(recordMediaUrl(media("d")));
  const first = runLight(
    run({
      artifacts: [
        picks([{ name: "Samsung T9", digest: "c" }, { name: "Crucial X10" }]),
      ] as WorkExecutionFact["artifacts"],
    }),
  );
  expect(first.picture).toBe(recordMediaUrl(media("c")));
  // A page framed by a step that was not a read still stands for the run.
  const execution = run({ steps: [], artifacts: [] });
  const framed = runLight(execution, [
    {
      execution: execution.id,
      attempt: "at1",
      step: "open1",
      url: "https://www.apple.com/mac-mini/",
      live: false,
      frame: { generation: 1, width: 1280, height: 800 },
    },
    {
      execution: "another-run",
      attempt: "at2",
      step: "r9",
      url: "https://example.org/",
      live: false,
      frame: { generation: 1, width: 1280, height: 800 },
    },
  ]);
  expect(framed.picture).toContain("frame/at1/open1/1");
  expect(runLight(execution, []).picture).toBeNull();
});
