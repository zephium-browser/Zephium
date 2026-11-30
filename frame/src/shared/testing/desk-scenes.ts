/** Desks as native would hold them for one Space, answering the desk contract in memory. */
import type {
  DeskCanvas_Serialize,
  DeskIntentV1_Deserialize,
  DeskPoint,
  DeskResponseV1_Serialize,
  DeskThingRef_Deserialize,
  WorkEnvironmentSummary,
  WorkFailureV1,
  HeldDeskV1,
} from "$shared/ipc/bindings";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

type Seed = {
  title?: string;
  requests?: string[];
  searches?: number;
  pages?: number;
  unreadable?: number;
  ago: number;
};

export const SIX: readonly Seed[] = [
  {
    title: "Lisbon in March",
    requests: ["flights to lisbon march"],
    searches: 5,
    pages: 14,
    ago: 9 * MINUTE,
  },
  {
    requests: ["standing desk under 400", "flexispot e7 review"],
    searches: 3,
    pages: 6,
    ago: 2 * HOUR,
  },
  { title: "Kitchen", requests: ["induction hob 60cm"], searches: 7, pages: 23, ago: 26 * HOUR },
  { requests: ["typescript satisfies operator"], searches: 2, pages: 4, ago: 3 * DAY },
  {
    title: "Taxes 2026",
    requests: ["home office deduction"],
    searches: 4,
    pages: 9,
    unreadable: 1,
    ago: 15 * DAY,
  },
  { ago: 38 * DAY },
];

export const ONE: readonly Seed[] = [
  { requests: ["stripe pricing"], searches: 3, pages: 5, ago: 4 * MINUTE },
];

const HELD: readonly Omit<HeldDeskV1, "confirmation">[] = [
  {
    key: "17",
    id: "01JDESKHELD000000000000001",
    space: null,
    title: "Reading list",
    reason: "missing_space",
  },
  { key: "42", id: null, space: null, title: null, reason: "unreadable_body" },
];

type Step = DeskIntentV1_Deserialize["kind"];

export type DeskScene = {
  call(intent: DeskIntentV1_Deserialize): Promise<DeskResponseV1_Serialize>;
  /** The next request of this kind is refused with this class. */
  refuse(step: Step, error: WorkFailureV1): void;
};

const id = (at: number) => `01JDESK${String(at).padStart(19, "0")}`;

function put(
  canvas: DeskCanvas_Serialize,
  thing: DeskThingRef_Deserialize,
  placement: DeskPoint | null,
) {
  if (thing.search !== undefined) {
    canvas.searches = [
      ...canvas.searches.filter((row) => row.search !== thing.search),
      { search: thing.search, placement },
    ];
  } else if (thing.page !== undefined) {
    canvas.pages = [
      ...canvas.pages.filter((row) => row.page !== thing.page),
      { page: thing.page, placement },
    ];
  } else if (thing.request !== undefined) {
    canvas.requests = [
      ...canvas.requests.filter((row) => row.request !== thing.request),
      { request: thing.request, placement },
    ];
  } else {
    canvas.things = canvas.things.map((row) =>
      row.element === thing.element ? { ...row, placement } : row,
    );
  }
}

export function deskScene(
  seeds: readonly Seed[] = SIX,
  held: readonly Omit<HeldDeskV1, "confirmation">[] = HELD,
  options: { now?: number; delay?: number; space?: string } = {},
): DeskScene {
  const now = options.now ?? Date.now();
  const space = options.space ?? "space";
  let made = 0;
  let elements = 0;
  const summary = (seed: Seed): WorkEnvironmentSummary => {
    made++;
    const requests = seed.requests ?? [];
    return {
      id: id(made),
      space,
      title: seed.title ?? "",
      lifecycle: "active",
      revision: "1",
      name: null,
      requests,
      touched_ms: String(now - seed.ago),
      opened_ms: String(now - seed.ago),
      searches: seed.searches ?? requests.length,
      pages: seed.pages ?? 0,
      pictures: 0,
      unreadable: seed.unreadable ?? 0,
      empty: !seed.searches && !seed.pages && requests.length === 0,
    };
  };
  let desks = seeds.map(summary);
  let selected: string | null = desks[0]?.id ?? null;
  let aside = held.map((one) => ({ ...one, confirmation: "1" }));
  const refusals = new Map<Step, WorkFailureV1>();
  const canvases = new Map<string, DeskCanvas_Serialize>();
  const bump = (desk: WorkEnvironmentSummary) => ({
    ...desk,
    revision: String(Number(desk.revision) + 1),
  });
  const words = (desk: WorkEnvironmentSummary) =>
    [desk.title, ...desk.requests].join(" ").toLowerCase();

  function canvasAnswer(
    intent: Extract<
      DeskIntentV1_Deserialize,
      { kind: "contents" | "place" | "tidy" | "add" | "remove" }
    >,
  ): DeskResponseV1_Serialize {
    if (intent.desk !== selected) return { kind: "error", error: "not_found" };
    const current = canvases.get(intent.desk) ?? {
      id: intent.desk,
      view_revision: "1",
      searches: [],
      requests: [],
      pages: [],
      things: [],
    };
    if (intent.kind === "contents") return { kind: "contents", contents: current };
    const next = { ...current, view_revision: String(Number(current.view_revision) + 1) };
    switch (intent.kind) {
      case "place":
      case "tidy": {
        if (intent.expected !== current.view_revision) return { kind: "error", error: "conflict" };
        if (intent.kind === "place") {
          for (const { thing, x, y } of intent.changes) put(next, thing, { x, y });
        } else {
          for (const thing of intent.things) put(next, thing, null);
        }
        break;
      }
      case "add": {
        if (current.things.some((thing) => thing.resource === intent.resource))
          return { kind: "error", error: "conflict" };
        const titles = {
          note: "Untitled",
          checklist: "Checklist",
          table: "Table",
          calendar: "Calendar",
        };
        next.things = [
          ...current.things,
          {
            element: id(++elements),
            kind: intent.resource_kind,
            resource: intent.resource,
            title: titles[intent.resource_kind],
            placement: intent.at,
          },
        ];
        break;
      }
      case "remove":
        next.things = current.things.filter((thing) => thing.element !== intent.element);
        if (next.things.length === current.things.length)
          return { kind: "error", error: "not_found" };
        break;
    }
    canvases.set(intent.desk, next);
    return { kind: "canvas_applied", view_revision: next.view_revision, replayed: false };
  }

  function answer(intent: DeskIntentV1_Deserialize): DeskResponseV1_Serialize {
    const refused = refusals.get(intent.kind);
    if (refused) {
      refusals.delete(intent.kind);
      return { kind: "error", error: refused };
    }
    switch (intent.kind) {
      case "list": {
        const from =
          intent.after === null ? 0 : desks.findIndex((one) => one.id === intent.after) + 1;
        const page = desks.slice(from, from + intent.limit);
        const next = from + intent.limit < desks.length ? (page.at(-1)?.id ?? null) : null;
        return { kind: "listed", desks: page, next, selected, held: aside.length };
      }
      case "create": {
        const desk = summary({ title: intent.title, ago: 0 });
        desks = [desk, ...desks];
        selected = desk.id;
        return { kind: "selected", id: desk.id };
      }
      case "open": {
        const desk = desks.find((one) => one.id === intent.id);
        if (!desk) return { kind: "error", error: "not_found" };
        selected = desk.id;
        desks = desks.map((one) =>
          one.id === desk.id ? { ...one, opened_ms: String(Date.now()) } : one,
        );
        return { kind: "selected", id: desk.id };
      }
      case "rename": {
        const desk = desks.find((one) => one.id === intent.id);
        if (!desk) return { kind: "error", error: "not_found" };
        if (desk.revision !== intent.revision) return { kind: "error", error: "conflict" };
        const next = bump({ ...desk, title: intent.title });
        desks = desks.map((one) => (one.id === desk.id ? next : one));
        return { kind: "renamed", id: desk.id, revision: next.revision };
      }
      case "confirm_delete": {
        const desk = desks.find((one) => one.id === intent.id);
        if (!desk) return { kind: "error", error: "not_found" };
        return {
          kind: "confirmation",
          id: desk.id,
          confirmation: desk.revision,
          unreadable: desk.unreadable ?? 0,
        };
      }
      case "delete": {
        const desk = desks.find((one) => one.id === intent.id);
        if (!desk) return { kind: "error", error: "not_found" };
        if (desk.revision !== intent.confirmation) return { kind: "error", error: "conflict" };
        desks = desks.filter((one) => one.id !== desk.id);
        canvases.delete(desk.id);
        if (selected === desk.id) selected = desks[0]?.id ?? null;
        return { kind: "erased", files_pending: false, held: aside.length };
      }
      case "find": {
        const terms = intent.query.toLowerCase().split(/\s+/u).filter(Boolean);
        const found = desks.filter((one) => terms.every((term) => words(one).includes(term)));
        return { kind: "found", desks: found.slice(0, intent.limit), held: aside.length };
      }
      case "keep_destination":
        return { kind: "error", error: "not_found" };
      case "held_list":
        return { kind: "held", desks: aside.slice(0, intent.limit), next: null };
      case "held_delete": {
        const one = aside.find((desk) => desk.key === intent.key);
        if (!one || one.confirmation !== intent.confirmation)
          return { kind: "error", error: "conflict" };
        aside = aside.filter((desk) => desk.key !== intent.key);
        return { kind: "erased", files_pending: false, held: aside.length };
      }
      case "held_move": {
        const one = aside.find((desk) => desk.key === intent.key);
        if (!one || one.id === null) return { kind: "error", error: "invalid" };
        aside = aside.filter((desk) => desk.key !== intent.key);
        const desk = summary({ title: one.title ?? "", searches: 2, pages: 3, ago: 40 * DAY });
        desks = [...desks, { ...desk, id: one.id, space: intent.space }];
        return { kind: "applied" };
      }
      case "desk_threads":
      case "moment_ledger":
      case "thread_move_moment":
      case "thread_split":
      case "page_pin":
        return { kind: "error", error: "not_found" };
      case "page_restore":
      case "open_page":
        return intent.desk === selected
          ? { kind: "applied" }
          : { kind: "error", error: "conflict" };
      case "contents":
      case "place":
      case "tidy":
      case "add":
      case "remove":
        return canvasAnswer(intent);
    }
  }

  return {
    call: (intent) =>
      new Promise((done) => setTimeout(() => done(answer(intent)), options.delay ?? 0)),
    refuse: (step, error) => refusals.set(step, error),
  };
}
