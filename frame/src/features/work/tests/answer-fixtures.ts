import type {
  WorkArtifactDataV1,
  WorkComparisonV1,
  WorkContinuationV1,
  WorkExecutionFact,
  WorkPartFactV1,
  WorkPickV1,
  WorkRecordMediaRefV1,
  WorkRuntimeProjection,
  WorkStepFact,
} from "$shared/ipc/bindings";
import { runScene, type BoardScene } from "./board-fixtures";

/**
 * Answers as the lead leaves them for two real asks: a pasted pair of Allegro
 * SSD listings and a GPU comparison for local AI. Names, prices and figures
 * are the ones the live runs read; pictures are drawn stand-ins served by the
 * look test's routes.
 */

const PROFILE = "01J8Z7V6Q5N4M3K2H1G0F9E8D7";
const LIMITS = {
  model_tokens: 1_000_000,
  cost_micro_usd: 3_000_000,
  operations: 256,
  timeout_seconds: 1800,
  max_workers: 4,
};

/** Product photos by their record digest, as the host admitted them from each listing. */
export const RECORD_PICTURES: Record<string, string> = {};
/** Page frames by the read step that captured them. */
export const PAGE_FRAMES: Record<string, string> = {};

let records = 0;
function record(execution: string, file: string): WorkRecordMediaRefV1 {
  const digest = (++records).toString(16).padStart(64, "0");
  RECORD_PICTURES[digest] = file;
  return {
    profile: PROFILE,
    work: `${execution}-work`,
    execution,
    attempt: "attempt",
    step: `${execution}-publish-0`,
    extraction: `${execution}-extraction`,
    record: records,
    source: "b".repeat(64),
    digest,
    width: 480,
    height: 480,
    origin: "native_fetch",
  };
}

type Read = {
  url: string;
  title: string;
  goal?: string;
  part?: string;
  frame?: string;
  failed?: string;
  /** The lead's recorded purpose; without it the goal stays on the read as older runs left it. */
  field?: string;
  offer?: boolean;
};
type Made = {
  id: string;
  title: string;
  data: WorkArtifactDataV1;
  cite?: number[];
  comparison?: WorkComparisonV1;
};

function lead(
  id: string,
  request: string,
  {
    parts = [],
    said,
    searches = [],
    reads = [],
    made = [],
    answered = true,
    citations = [],
    note,
    continuation,
  }: {
    parts?: WorkPartFactV1[];
    said: string;
    searches?: { query: string; part?: string }[];
    reads?: Read[];
    made?: Made[];
    answered?: boolean;
    citations?: { url: string; title: string; snippet?: string }[];
    note?: string;
    continuation?: WorkContinuationV1;
  },
): WorkExecutionFact {
  const evidence = `${id}-evidence`;
  const steps: WorkStepFact[] = [
    { id: `${id}-turn-0`, turn: 1, kind: { kind: "turn" }, status: "succeeded", note: said },
    ...searches.map((search, index): WorkStepFact => ({
      id: `${id}-search-${index}`,
      turn: 2,
      kind: { kind: "search", query: search.query },
      status: "succeeded",
      ...(search.part ? { part: search.part } : {}),
      ...(index === 0 && citations.length ? { evidence } : {}),
    })),
    ...reads.map((read, index): WorkStepFact => {
      const step = `${id}-read-${index}`;
      if (read.frame) PAGE_FRAMES[step] = read.frame;
      return {
        id: step,
        turn: 3,
        kind: {
          kind: "read",
          url: read.url,
          ...(read.goal && !read.field ? { goal: read.goal } : {}),
        },
        status: read.failed ? "failed" : "succeeded",
        ...(read.part ? { part: read.part } : {}),
        ...(read.failed ? { note: read.failed } : {}),
        ...(read.offer
          ? {
              measurements: { site_session_offer: true } as NonNullable<
                WorkStepFact["measurements"]
              >,
            }
          : {}),
        local: {
          page_title: read.title,
          ...(read.goal && read.field ? { purpose: { intent: read.goal, field: read.field } } : {}),
        } as NonNullable<WorkStepFact["local"]>,
      };
    }),
    ...made.map((entry, index): WorkStepFact => ({
      id: `${id}-publish-${index}`,
      turn: 4 + index,
      kind: { kind: "publish" },
      status: "succeeded",
      artifacts: [entry.id],
      ...(entry.comparison
        ? { local: { comparison: entry.comparison } as NonNullable<WorkStepFact["local"]> }
        : {}),
      note:
        entry.data.kind === "reply" ? "Placed the answer" : `Placed ${entry.title.toLowerCase()}`,
    })),
    {
      id: `${id}-finish`,
      turn: 4 + made.length,
      kind: { kind: "finish", answered },
      status: "succeeded",
      ...(note ? { note } : {}),
      ...(continuation ? { local: { continuation } as NonNullable<WorkStepFact["local"]> } : {}),
    } as WorkStepFact,
  ];
  return {
    id,
    approved_revision: "1",
    status: "completed",
    attempts: [],
    spec: {
      plan_revision: "1",
      request,
      limits: LIMITS,
      nodes: [
        {
          node: "agent",
          parent: null,
          capability: {
            kind: "agent",
            grant: {
              provider: "browser",
              model: "duckduckgo",
              max_turns: 255,
              max_steps: 255,
              browse_hops: 4,
              lead: { provider: "cloud", wire: "open_ai_responses", model: "gpt-6-luna" },
            },
          },
          limits: LIMITS,
        },
      ],
    } as WorkExecutionFact["spec"],
    parts,
    artifacts: made.map((entry) => ({
      version: 1,
      id: entry.id,
      execution: id,
      node: "agent",
      attempt: "attempt",
      output: entry.title,
      title: entry.title,
      data: entry.data,
      evidence: (entry.cite ?? []).map((source_id) => ({ extraction_id: evidence, source_id })),
      review: "mechanical",
      presentation: "automatic",
    })),
    provider_evidence: citations.length
      ? [
          {
            id: evidence,
            node: "agent",
            attempt: "attempt",
            evidence: {
              version: 1,
              provider: "open_ai",
              model: "gpt-6-luna",
              response_model: "gpt-6-luna",
              response_id: "resp",
              search_call_id: "ws",
              answer: "",
              citations: citations.map((cite) => ({
                ...cite,
                snippet: cite.snippet ?? "",
                start_index: 0,
                end_index: 1,
              })),
              actual_input_tokens: 10,
              actual_output_tokens: 10,
            },
          },
        ]
      : [],
    user_artifacts: [],
    steps,
  } as WorkExecutionFact;
}

function projection(executions: WorkExecutionFact[]): WorkRuntimeProjection {
  return {
    version: 1,
    interrupted: [],
    executions,
    work: { objective: executions[0]!.spec.request } as WorkRuntimeProjection["work"],
  } as WorkRuntimeProjection;
}

const WD = "https://allegro.pl/oferta/wd-my-passport-ssd-500gb-usb-c-1050-mb-s-15622093318";
const SC610 = "https://allegro.pl/oferta/dysk-zewnetrzny-ssd-adata-sc610-500gb-usb-3-2-13398765412";
const FF952 = "https://allegro.pl/oferta/fanxiang-ff952-512gb-ssd-zewnetrzny-usb-c-16011873455";
const SE880 = "https://allegro.pl/oferta/adata-se880-500gb-ssd-usb-c-2000-mb-s-12840553917";

function ssdPicks(execution: string, pictured: boolean): WorkPickV1[] {
  const photo = (file: string) => (pictured ? { record_media: record(execution, file) } : {});
  return [
    {
      name: "ADATA SC610 500GB",
      ...photo("ssd-adata-sc610.svg"),
      logo_host: "adata.com",
      url: SC610,
      price: { display: "342,42 zł", amount: "342.42", currency: "PLN" },
      rating: { value: "4.94", max: 5, count: 559 },
      facts: [
        { label: "Read speed", value: "550 MB/s", kind: "text" },
        { label: "Interface", value: "USB 3.2 Gen 2, USB-A", kind: "text" },
        { label: "Warranty", value: "3 years", kind: "text" },
      ],
      why: "Cheapest of the four, but half the WD's speed and a USB-A cable.",
      source: 1,
    },
    {
      name: "WD My Passport SSD 500GB",
      ...photo("ssd-wd-my-passport.svg"),
      logo_host: "westerndigital.com",
      url: WD,
      price: { display: "359,00 zł", amount: "359", currency: "PLN" },
      rating: { value: "4.85", max: 5, count: 1864 },
      facts: [
        { label: "Read speed", value: "1,050 MB/s", kind: "text" },
        { label: "Interface", value: "USB 3.2 Gen 2, USB-C", kind: "text" },
        { label: "Warranty", value: "5 years", kind: "text" },
      ],
      why: "Twice the SC610's speed and a 5-year warranty for 17 zł more.",
      recommended: true,
      source: 0,
    },
    {
      name: "Fanxiang FF952 512GB",
      ...photo("ssd-fanxiang-ff952.svg"),
      url: FF952,
      price: { display: "398,00 zł", amount: "398", currency: "PLN" },
      rating: { value: "4.93", max: 5, count: 59 },
      facts: [
        { label: "Read speed", value: "1,050 MB/s", kind: "text" },
        { label: "Seller score", value: "99.2", kind: "text" },
      ],
      why: "As fast as the WD, but few reviews and an unknown maker.",
      source: 2,
    },
    {
      name: "ADATA SE880 500GB",
      // A banner from another site on the same results page: never this drive's photo.
      image_candidates: ["https://www.apple.com/v/iphone/home/images/overview/hero.jpg"],
      logo_host: "adata.com",
      url: SE880,
      price: { display: "501,45 zł", amount: "501.45", currency: "PLN" },
      rating: { value: "4.94", max: 5, count: 1421 },
      facts: [{ label: "Read speed", value: "2,000 MB/s", kind: "text" }],
      why: "Fastest, but 100 zł over your budget.",
      source: 3,
    },
  ];
}

const SSD_CITES = [
  { url: WD, title: "WD My Passport SSD 500GB USB-C 1050 MB/s - Allegro" },
  { url: SC610, title: "Dysk zewnętrzny SSD ADATA SC610 500GB USB 3.2 - Allegro" },
  { url: FF952, title: "Fanxiang FF952 512GB SSD zewnętrzny USB-C - Allegro" },
  { url: SE880, title: "ADATA SE880 500GB SSD USB-C 2000 MB/s - Allegro" },
];

/** The comparison the lead records on a publish: candidates by id, each tied to a cited source. */
function compared(
  execution: string,
  required: string[],
  recommended: string | null,
  rows: {
    id: string;
    name: string;
    url: string;
    source: number;
    values?: Record<string, string>;
  }[],
): WorkComparisonV1 {
  const link = (source_id: number) => ({ extraction_id: `${execution}-evidence`, source_id });
  return {
    required,
    recommended,
    candidates: rows.map((row) => ({
      id: row.id,
      name: row.name,
      url: row.url,
      source: link(row.source),
      values: Object.entries(row.values ?? {}).map(([field, value]) => ({
        field,
        value,
        source: link(row.source),
      })),
    })),
  };
}

/** Two pasted Allegro listings, compared with what else fits under 400 zł. */
export function ssdScene(): BoardScene {
  const id = "ssd";
  const part = "ssd-listings";
  const execution = lead(
    id,
    `Which of these is the better buy? ${WD} ${SC610} Or is there something better under 400 zł?`,
    {
      said: "I'm opening both listings, then looking for faster drives under 400 zł on Allegro.",
      parts: [
        {
          id: part,
          title: "Allegro listings",
          helper: "browser",
          goal: "Compare price, speed and ratings of 500 GB external SSDs on Allegro",
          state: "done",
          started_ms: "1796406346471",
          ended_ms: "1796406407934",
          summary: "4 drives priced and rated",
        },
      ],
      searches: [{ query: "zewnętrzny dysk SSD 500GB USB-C allegro", part }],
      reads: [
        {
          url: WD,
          title: SSD_CITES[0]!.title,
          part,
          frame: "page-allegro-wd.svg",
          goal: "Check the WD's price, speed and seller ratings",
          field: "price",
        },
        {
          url: SC610,
          title: SSD_CITES[1]!.title,
          part,
          frame: "page-allegro-sc610.svg",
          goal: "Check the SC610's price, speed and seller ratings",
          field: "price",
        },
        {
          url: FF952,
          title: SSD_CITES[2]!.title,
          part,
          frame: "page-allegro-ff952.svg",
          goal: "See if a faster drive fits under 400 zł",
          field: "read speed",
        },
      ],
      citations: SSD_CITES,
      made: [
        {
          id: "ssd-picks",
          title: "External SSDs",
          data: { kind: "picks", facet: "product", items: ssdPicks(id, true) },
          cite: [1, 2, 3, 4],
          comparison: compared(id, ["price", "read speed"], "wd", [
            { id: "sc610", name: "ADATA SC610 500GB", url: SC610, source: 2 },
            { id: "wd", name: "WD My Passport SSD 500GB", url: WD, source: 1 },
            { id: "ff952", name: "Fanxiang FF952 512GB", url: FF952, source: 3 },
            { id: "se880", name: "ADATA SE880 500GB", url: SE880, source: 4 },
          ]),
        },
        {
          id: "ssd-sheet",
          title: "Drives compared",
          data: {
            kind: "sheet",
            columns: [
              { label: "Drive", kind: "entity" },
              { label: "Read speed", kind: "number", unit: "MB/s", best: "max" },
              { label: "Warranty", kind: "text" },
            ],
            rows: [
              { cells: ["WD My Passport SSD 500GB", "1050", "5 years"] },
              { cells: ["ADATA SC610 500GB", "550", "3 years"] },
              { cells: ["Fanxiang FF952 512GB", "1050", "3 years"] },
            ],
          },
          cite: [1, 2, 3],
        },
        {
          id: "ssd-answer",
          title: "Answer",
          data: {
            kind: "reply",
            headline: "WD My Passport SSD 500GB is the better buy",
            text: "For 17 zł more than the ADATA SC610 you get twice the read speed, USB-C and a 5-year warranty. The Fanxiang matches its speed but costs more and has only 59 reviews; the SE880 is faster still but over your budget.",
            figures: [
              { label: "Price", value: "359,00 zł" },
              { label: "Read speed", value: "1,050 MB/s" },
              { label: "Warranty", value: "5 years" },
            ],
            points: [],
          },
          cite: [1, 2],
        },
      ],
    },
  );
  return runScene("ssd", projection([execution]));
}

/** The same ask with Allegro walled off by a bot check: what it could verify, and one way on. */
export function ssdPartialScene(): BoardScene {
  const id = "ssdp";
  const part = "ssdp-listings";
  const CENEO_SC610 = "https://www.ceneo.pl/112530671";
  const CENEO_WD = "https://www.ceneo.pl/130948270";
  const GAPS =
    "Still missing rating. This site requires a person to pass a check. Open allegro.pl to check.";
  const execution = lead(id, "Find the best external SSD around 500 GB under 400 zł on Allegro", {
    said: "I'm checking Allegro listings for 500 GB external SSDs under 400 zł.",
    parts: [
      {
        id: part,
        title: "Allegro listings",
        helper: "browser",
        goal: "Compare price, speed and ratings of 500 GB external SSDs on Allegro",
        state: "failed",
        started_ms: "1796406346471",
        ended_ms: "1796406407934",
        summary: "Allegro asked for a human check",
        need: { kind: "check", host: "allegro.pl" },
      },
    ],
    searches: [{ query: "zewnętrzny dysk SSD 500GB cena", part }],
    reads: [
      {
        url: "https://allegro.pl/kategoria/dyski-zewnetrzne-ssd-257398",
        title: "Dyski zewnętrzne SSD - Allegro",
        part,
        failed: "The page asked for a human check",
        goal: "List 500 GB drives under 400 zł",
        field: "price",
        offer: true,
      },
      {
        url: CENEO_SC610,
        title: "ADATA SC610 500GB - Ceneo.pl",
        part,
        goal: "Compare shop prices for the SC610",
        field: "price",
      },
      {
        url: CENEO_WD,
        title: "WD My Passport SSD 500GB - Ceneo.pl",
        part,
        goal: "Compare shop prices for the WD",
        field: "price",
      },
    ],
    citations: [
      { url: CENEO_SC610, title: "ADATA SC610 500GB - Ceneo.pl" },
      { url: CENEO_WD, title: "WD My Passport SSD 500GB - Ceneo.pl" },
    ],
    answered: false,
    note: GAPS,
    continuation: { kind: "open_site", site: "allegro.pl", reason: "challenge" },
    made: [
      {
        id: "ssdp-picks",
        title: "External SSDs",
        data: {
          kind: "picks",
          facet: "product",
          items: [
            {
              name: "ADATA SC610 500GB",
              logo_host: "adata.com",
              url: CENEO_SC610,
              price: { display: "od 329 zł", amount: "329", currency: "PLN" },
              facts: [{ label: "Read speed", value: "550 MB/s", kind: "text" }],
              source: 0,
            },
            {
              name: "WD My Passport SSD 500GB",
              logo_host: "westerndigital.com",
              url: CENEO_WD,
              price: { display: "od 349 zł", amount: "349", currency: "PLN" },
              facts: [{ label: "Read speed", value: "1,050 MB/s", kind: "text" }],
              recommended: true,
              source: 1,
            },
          ],
        },
        cite: [1, 2],
        comparison: compared(id, ["price", "rating"], "wd", [
          { id: "sc610", name: "ADATA SC610 500GB", url: CENEO_SC610, source: 1 },
          { id: "wd", name: "WD My Passport SSD 500GB", url: CENEO_WD, source: 2 },
        ]),
      },
      {
        id: "ssdp-answer",
        title: "Answer",
        data: {
          kind: "reply",
          headline: "WD My Passport SSD 500GB looks like the best buy so far",
          text: `Ceneo lists it from 349 zł with twice the SC610's read speed. ${GAPS}`,
          figures: [],
          points: [],
        },
        cite: [2],
      },
    ],
  });
  return runScene("ssd-partial", projection([execution]));
}

const N5090 = "https://www.nvidia.com/en-us/geforce/graphics-cards/50-series/rtx-5090/";
const N3090 = "https://www.nvidia.com/en-us/geforce/graphics-cards/30-series/rtx-3090/";
const XTX =
  "https://www.amd.com/en/products/graphics/desktops/radeon/7000-series/amd-radeon-rx-7900xtx.html";
const REVIEW = "https://llmconfigurator.com/en/guides/rtx-5090-vs-4090-llm";

/** The GPU comparison for local AI and gaming: one verdict, one table, its bandwidth as bars. */
export function rtxScene(): BoardScene {
  const id = "rtx";
  const part = "rtx-research";
  const nvidia = { logo_host: "nvidia.com" };
  const execution = lead(
    id,
    "Tell me about the Nvidia RTX 5090 and compare it with the 4090, 3090 and AMD RX cards for local AI models and gaming",
    {
      said: "I'm checking current specs and the local-AI and gaming trade-offs across Nvidia and AMD cards.",
      parts: [
        {
          id: part,
          title: "GPU research",
          helper: "research",
          goal: "Verify card specs and practical AI and gaming trade-offs",
          state: "done",
          started_ms: "1796406346471",
          ended_ms: "1796406407934",
          summary: "Specs, bandwidth and local-AI fit for four cards",
        },
      ],
      searches: [
        { query: "RTX 5090 specifications 32GB GDDR7 memory bandwidth", part },
        { query: "RTX 5090 vs 4090 local LLM tokens per second", part },
      ],
      reads: [
        {
          url: N5090,
          title: "GeForce RTX 5090 Graphics Cards | NVIDIA",
          part,
          frame: "page-nvidia-5090.svg",
          goal: "Confirm the 5090's memory and launch price",
          field: "memory",
        },
        {
          url: XTX,
          title: "AMD Radeon™ RX 7900 XTX",
          part,
          frame: "page-amd-7900xtx.svg",
          goal: "Check the 7900 XTX's memory and bandwidth",
          field: "bandwidth",
        },
        {
          url: REVIEW,
          title: "RTX 5090 vs RTX 4090 for Local AI: Full Benchmark Comparison (2026)",
          part,
          frame: "page-review.svg",
          goal: "Find measured local-LLM speed for both cards",
          field: "tokens per second",
        },
        {
          url: N3090,
          title: "GeForce RTX 3090 Family | NVIDIA",
          part,
          goal: "Confirm the 3090's memory",
          field: "memory",
        },
      ],
      citations: [
        { url: N5090, title: "GeForce RTX 5090 Graphics Cards | NVIDIA" },
        { url: XTX, title: "AMD Radeon™ RX 7900 XTX" },
        { url: REVIEW, title: "RTX 5090 vs RTX 4090 for Local AI" },
        { url: N3090, title: "GeForce RTX 3090 Family | NVIDIA" },
      ],
      made: [
        {
          id: "rtx-sheet",
          title: "GPUs for local AI",
          data: {
            kind: "sheet",
            columns: [
              { label: "GPU", kind: "entity" },
              { label: "VRAM", kind: "text" },
              { label: "Memory bandwidth", kind: "number", unit: "GB/s", best: "max" },
              { label: "Power", kind: "number", unit: "W", best: "min" },
              { label: "Launch price", kind: "money", currency: "USD" },
              { label: "Local AI fit", kind: "text" },
            ],
            rows: [
              {
                cells: [
                  "RTX 4090",
                  "24 GB GDDR6X",
                  "1008",
                  "450",
                  "1599",
                  "Excellent CUDA support; 24 GB caps model size",
                ],
                entity: nvidia,
              },
              {
                cells: [
                  "RTX 5090",
                  "32 GB GDDR7",
                  "1792",
                  "575",
                  "1999",
                  "Largest quantized models of the four; fastest tokens per second",
                ],
                entity: nvidia,
              },
              {
                cells: [
                  "RTX 3090",
                  "24 GB GDDR6X",
                  "936",
                  "350",
                  "1499",
                  "Cheapest 24 GB used; similar speed to the 4090 when a model fits",
                ],
                entity: nvidia,
              },
              {
                cells: [
                  "Radeon RX 7900 XTX",
                  "24 GB GDDR6",
                  "960",
                  "355",
                  "999",
                  "Cost-efficient for 7–14B models; ROCm support is narrower than CUDA",
                ],
                entity: { logo_host: "amd.com" },
              },
            ],
          },
          cite: [1, 2, 3, 4],
          comparison: compared(id, ["memory", "bandwidth"], "rtx-5090", [
            {
              id: "rtx-4090",
              name: "RTX 4090",
              url: "https://www.nvidia.com/en-us/geforce/graphics-cards/40-series/rtx-4090/",
              source: 3,
            },
            { id: "rtx-5090", name: "RTX 5090", url: N5090, source: 1 },
            { id: "rtx-3090", name: "RTX 3090", url: N3090, source: 4 },
            { id: "rx-7900-xtx", name: "Radeon RX 7900 XTX", url: XTX, source: 2 },
          ]),
        },
        {
          id: "rtx-answer",
          title: "Answer",
          data: {
            kind: "reply",
            headline: "RTX 5090 is the strongest single-GPU choice for local AI",
            text: "Its 32 GB of GDDR7 and 1,792 GB/s of bandwidth hold larger quantized models and run them faster than any of the 24 GB cards. For 7–14B models the cheaper 4090 or a used 3090 is better value; the RX 7900 XTX is a strong 4K gaming card if your AI tools support ROCm.",
            figures: [
              { label: "VRAM", value: "32 GB GDDR7" },
              { label: "Bandwidth", value: "1,792 GB/s" },
              { label: "Launch price", value: "$1,999" },
            ],
            points: ["A 70B model at Q4 still needs more than one card's 32 GB."],
          },
          cite: [1, 3],
        },
      ],
    },
  );
  return runScene("rtx", projection([execution]));
}
