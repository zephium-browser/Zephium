import { preferences } from "$domain/preferences";
import { shortcutPrefix, emptyShortcutBackspace } from "$shared/lib/search-shortcuts";
import { tick, untrack } from "svelte";
import type { IconSvgElement } from "@hugeicons/svelte";
import { CheckListIcon, Clock01Icon, Home01Icon, Search01Icon } from "@hugeicons/core-free-icons";
import * as m from "$shared/i18n/messages";
import type {
  OperationDisposition,
  PanelState,
  SearchResult,
  ToolKind,
} from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { settle } from "$domain/operations";
import type { HomeSuggestion } from "$domain/home";
import { createSearchController, type SearchSnapshot } from "./search-controller";
import { calculate, type Calculation } from "./calculator";
import {
  arrange,
  completionSuffix,
  completionTarget,
  resultIdentity,
  resultSection,
  type ResultSection,
} from "./search-model";
import { deskSearchOf } from "./kinds";

export type Destination = {
  kind: ToolKind;
  label: string;
  icon: IconSvgElement;
  /** Shown beside the destination wherever it is offered. */
  keys?: string[];
};

/** Short confirmation of something done without leaving the launcher. */
export type SurfaceNotice = "opened" | "copied" | "answer";

export type SurfaceRow = {
  id: string;
  title: string;
  section: ResultSection;
  result: SearchResult | null;
  tool: ToolKind | null;
  icon: IconSvgElement | null;
  /** A shortcut that runs this row from anywhere in the launcher. */
  keys?: string[];
  /** Set on the row that answers arithmetic typed into the field. */
  calculation?: Calculation;
  /** Something Home already holds, run there rather than by native search. */
  home?: HomeSuggestion;
  /** The line under the title, where the row is not a native result. */
  detail?: string;
  /** What the row is, said at its edge, where the row is not a native result. */
  kind?: string;
  /** Shown but not runnable, as the search for words too long to search. */
  disabled?: boolean;
};

/** Earlier desk searches the frame still finds itself, until native offers them. */
const HOME_CAP = 2;
/** Sections that stand below earlier desk searches. */
const BELOW_HOME = new Set<ResultSection>(["history", "notes", "commands", "destinations"]);

/** Where what Home holds stands among native rows: in the earlier desk
 *  searches' place, after open pages and desks and before history. Once
 *  native offers earlier desk searches itself, the frame's own give way. */
export function withHome(native: readonly SurfaceRow[], home: readonly SurfaceRow[]): SurfaceRow[] {
  if (!home.length || native.some((row) => row.result?.kind === "desk_search")) return [...native];
  const at = native.findIndex((row) => BELOW_HOME.has(row.section));
  const cut = at === -1 ? native.length : at;
  return [...native.slice(0, cut), ...home.slice(0, HOME_CAP), ...native.slice(cut)];
}

/** Shared behaviour for both search hosts. The floating launcher and the New
 *  Tab capsule differ only in chrome; selection, coalescing, execution and
 *  cancellation are one implementation. */
export function createSearchSurface(options: {
  /** Set for New Tab, which binds a specific blank tab and anchors its list.
   *  The launcher instead binds each presentation through `begin`. */
  tabId: string | null;
  destinations: Destination[];
  onTool: (tool: ToolKind) => void;
  /** Saves the typed line as a task; resolves to the title saved, or null. */
  onCapture?: (text: string) => Promise<string | null>;
  captureKeys?: string[];
  /** The presentation offers only sites: no destinations and no capture. */
  sitesOnly?: () => boolean;
  watchDesk?: () => ((disposition: OperationDisposition | null) => boolean) | undefined;
  /** Home is on: what it holds is offered, and a search may start a map there. */
  home?: {
    suggest: (query: string) => readonly HomeSuggestion[];
    run: (suggestion: HomeSuggestion) => void;
  };
}) {
  const anchored = options.tabId !== null;

  let query = $state("");
  let results = $state<SearchResult[]>([]);
  let completion = $state<string | null>(null);
  /** The completion currently standing in the field, or null when the field
   *  holds only what was typed. */
  let applied = $state<string | null>(null);
  let answered = $state("");
  let pending = $state(false);
  let settled = $state(false);
  let error = $state<SearchSnapshot["error"]>("none");
  let failed = $state(false);
  let running = $state(false);
  let open = $state(!anchored);
  let selected = $state<string | null>(null);
  /** The user has aimed at a row. Until then the default is row 0, which is
   *  always the action for what they typed. */
  let moved = $state(false);
  let deleting = $state(false);
  /** What the field is actually showing, completion included. Deletion has to
   *  be judged against this: comparing against the typed text made backspace
   *  look broken, because removing the completion leaves the typed text the
   *  same length and the completion was immediately re-applied. */
  let displayed = $state("");
  let composing = $state(false);
  /** The title of a task just saved from this query, while the launcher says so. */
  let captured = $state<string | null>(null);
  let notice = $state<SurfaceNotice | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  const CAPTURE_ID = "capture:task";
  const CALCULATION_ID = "calculation";
  /** The search for what was typed, stood in when native could not answer. */
  const FALLBACK_ID = "typed:fallback";
  /** Rows forgotten with ⇧Delete, kept off the list until the next answer. */
  let forgotten = $state<readonly string[]>([]);
  /** The profile native answers for, which a forgotten visit belongs to. */
  let profile: string | null = null;
  /** Queued for the row that searches for what was typed, wherever it stands. */
  const TYPED = "\u0000typed";
  /** The launcher's current presentation; null while it is put away. */
  let context: PanelState | null = null;
  let presentation = 0;

  /** Intent expressed before the answer arrived. Resolved against the settled
   *  result set so a click or Enter is never silently dropped, and never runs
   *  an action the newer query no longer offers. `""` means "the first row",
   *  which is the typed action. */
  let queued: string | null = null;
  /** The queued run is a plain search, never a map on Home. */
  let queuedPlain = false;
  /** Long enough to read, short enough to be gone before the next action. */
  const NOTICE_MS = 1600;
  /** How long a dismissed launcher keeps what was typed. */
  const RESUME_MS = 30_000;

  let disposed = false;
  let list: HTMLElement | undefined;
  let controller: ReturnType<typeof createSearchController> | undefined;

  $effect(() => {
    void preferences.searchShortcuts();
    untrack(() => {
      if (controller && query && (!anchored || open)) controller.change(query);
    });
  });

  // At rest the host offers destinations on their own; typing their name
  // brings them into the list.
  const matchingTools = $derived(
    anchored || options.sitesOnly?.() || !query.trim()
      ? []
      : options.destinations.filter((destination) =>
          destination.label.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()),
        ),
  );

  // Native emits results already in section order, so rows keep that order and
  // destinations follow as their own run.
  // Answered here rather than natively: it is instant, needs no round trip,
  // and New Tab, which offers places rather than answers, never asks.
  const calculation = $derived(anchored ? null : calculate(query));

  const homeRows = $derived<SurfaceRow[]>(
    anchored && options.home && query.trim()
      ? options.home.suggest(query).map((suggestion) => ({
          id: `home:${suggestion.kind}:${suggestion.search}:${suggestion.kind === "row" ? suggestion.entry : ""}`,
          title: suggestion.kind === "row" ? suggestion.label : suggestion.text,
          section: "desk_searches" as const,
          result: null,
          tool: null,
          icon: suggestion.kind === "row" ? Home01Icon : Clock01Icon,
          home: suggestion,
          detail: suggestion.kind === "row" ? suggestion.place : "",
          kind: m.home_suggestion_kind(),
        }))
      : [],
  );

  const nativeRows = $derived<SurfaceRow[]>([
    // A sum typed into the field is a question; its answer is what Enter
    // should act on, ahead of searching the sum itself.
    ...(calculation
      ? [
          {
            id: CALCULATION_ID,
            title: calculation.text,
            section: "calculator" as const,
            result: null,
            tool: null,
            icon: null,
            calculation,
          },
        ]
      : []),
    // Editing a page's address, that page is no destination of its own.
    ...arrange(results, completion)
      .filter(
        (result) =>
          !(result.action.type === "ActivateTab" && result.action.id === context?.seed_tab) &&
          !forgotten.includes(resultIdentity(result)),
      )
      .map((result) => ({
        id: resultIdentity(result),
        // The row searching for what was typed reads the field as it is, so
        // it never lags a key behind while the next answer is on its way. A
        // row titled otherwise (a scoped search) keeps its own words.
        title:
          result.kind === "search" && result.title === answered.trim() && query.trim()
            ? query.trim()
            : result.title,
        section: resultSection(result),
        result,
        tool: null,
        icon: null,
      })),
    ...matchingTools.map((destination) => ({
      id: `tool:${destination.kind}`,
      title: destination.label,
      section: "destinations" as const,
      result: null,
      tool: destination.kind,
      icon: destination.icon,
      keys: destination.keys,
    })),
    // Anything typed can become a task, last so it never displaces the page or
    // search the line most often means.
    ...(query.trim() && !anchored && !options.sitesOnly?.() && options.onCapture
      ? [
          {
            id: CAPTURE_ID,
            title: m.launcher_capture({ text: query.trim() }),
            section: "commands" as const,
            result: null,
            tool: null,
            icon: CheckListIcon,
            keys: options.captureKeys,
          },
        ]
      : []),
  ]);
  // Native could not answer, or the words are too long to ask about: what was
  // typed still stands as its own search, never as an error line.
  const fallback = $derived<SurfaceRow | null>(
    error !== "none" && query.trim()
      ? {
          id: FALLBACK_ID,
          title: error === "too_long" ? m.field_search() : query.trim(),
          section: "search",
          result: null,
          tool: null,
          icon: Search01Icon,
          disabled: error === "too_long",
        }
      : null,
  );
  const rows = $derived(
    fallback
      ? [fallback]
      : withHome(
          nativeRows,
          homeRows.filter((row) => !forgotten.includes(row.id)),
        ),
  );
  /** The row Enter runs until the person aims at another: the typed action. */
  const lead = $derived(
    homeRows.length ? (rows.find((row) => row.result?.kind === "search") ?? rows[0]) : rows[0],
  );

  /** The row the field is currently showing the user, when a completion has
   *  been applied. Safari highlights this row, and Enter opens it. */
  const completed = $derived(completionTarget(rows, applied));

  const selectedId = $derived(
    rows.length === 0
      ? null
      : moved && selected && rows.some((row) => row.id === selected)
        ? selected
        : (completed?.id ?? lead!.id),
  );

  async function capture() {
    const text = query.trim();
    if (running || !text || !options.onCapture || options.sitesOnly?.()) return;
    const startedIn = presentation;
    running = true;
    failed = false;
    try {
      const title = await options.onCapture(text);
      if (disposed || startedIn !== presentation) return;
      running = false;
      if (title) {
        captured = title;
        fulfilled = true;
      } else failed = true;
    } catch {
      if (!disposed && startedIn === presentation) {
        running = false;
        failed = true;
      }
    }
  }

  function announce(value: SurfaceNotice) {
    clearTimeout(noticeTimer);
    notice = value;
    noticeTimer = setTimeout(() => (notice = null), NOTICE_MS);
  }

  /** Whether a row leads to an address, which is what can be opened behind the
   *  current tab or copied. */
  function addressOf(row: SurfaceRow | undefined): string | null {
    return row?.result?.action.type === "OpenUrl" ? row.result.action.url : null;
  }

  async function run(row: SurfaceRow, background = false, plain = false) {
    if (running || row.disabled) return;
    if (row.id === FALLBACK_ID) {
      ask(query, plain);
      return;
    }
    if (row.home) {
      options.home?.run(row.home);
      changed("");
      open = false;
      return;
    }
    if (row.id === CAPTURE_ID) {
      await capture();
      return;
    }
    if (row.calculation) {
      await copyText(String(row.calculation.value), "answer");
      return;
    }
    if (row.tool) {
      fulfilled = true;
      options.onTool(row.tool);
      return;
    }
    const expected = controller?.context();
    if (!row.result || !expected) return;
    // A mini window's launcher opens only in the foreground, as native does.
    background = background && !anchored && !options.sitesOnly?.() && !!addressOf(row);
    const startedIn = presentation;
    running = true;
    failed = false;
    const deskResult = options.watchDesk?.();
    try {
      const admission = anchored
        ? await settle(
            commands.newtabRun(row.result.action, plain ? { ...expected, plain: true } : expected),
          )
        : await commands.launcherRun(row.result.action, expected, background);
      const observed = "disposition" in admission && deskResult?.(admission.disposition);
      if (disposed || startedIn !== presentation) return;
      const rejected =
        !observed &&
        ("accepted" in admission
          ? !admission.accepted
          : admission.outcome === "failed" || admission.outcome === "rejected");
      running = false;
      const mapped =
        "disposition" in admission && admission.disposition?.reason === "home_map_started";
      if (rejected) failed = true;
      else if (mapped) {
        // The search went to Home as a map: the field is ready for the next one.
        changed("");
        open = false;
      } else if (anchored) open = false;
      else if (background) announce("opened");
      else fulfilled = true;
    } catch {
      if (!disposed && startedIn === presentation) {
        running = false;
        failed = true;
      }
    }
  }

  /** A mini window's launcher opens only in the foreground, so a background
   *  request there is an ordinary one, queued like it while results load. */
  const foregroundOnly = (background: boolean) => background && !options.sitesOnly?.();

  /** Runs now when the visible rows answer the current query, otherwise waits
   *  for the answer rather than doing nothing. */
  /** A destination, a capture or an answer does not depend on native. */
  const local = (row: SurfaceRow) =>
    !!row.tool ||
    !!row.home ||
    row.id === CAPTURE_ID ||
    row.id === CALCULATION_ID ||
    row.id === FALLBACK_ID;

  function activate(row: SurfaceRow, background = false, plain = false) {
    background = foregroundOnly(background);
    if (settled || local(row)) void run(row, background, plain);
    else if (!background) {
      queued = row.id;
      queuedPlain = plain;
    }
  }

  function resolveQueued() {
    if (queued === null || !settled || running) return;
    const target =
      queued === ""
        ? lead
        : queued === TYPED
          ? rows.find((row) => row.result?.kind === "search")
          : rows.find((row) => row.id === queued);
    const plain = queuedPlain;
    queued = null;
    queuedPlain = false;
    if (target) void run(target, false, plain);
  }

  async function move(offset: number) {
    if (!rows.length) return;
    const at = rows.findIndex((row) => row.id === selectedId);
    const next = at + offset;
    // The list does not wrap: up from the first row is back in the words,
    // where the row Enter runs is again the one for what was typed.
    if (next < 0) {
      moved = false;
      selected = null;
      return;
    }
    if (next >= rows.length || next === at) return;
    moved = true;
    selected = rows[next]!.id;
    await tick();
    list?.querySelector<HTMLElement>(`[aria-posinset="${next + 1}"]`)?.scrollIntoView({
      block: "nearest",
    });
  }

  // The page's own address, when the launcher opened to edit it. It is not
  // something typed, so it is never offered as a task.
  let seededQuery = "";
  function seed(value: string) {
    changed(value);
    seededQuery = value;
  }

  function changed(value: string) {
    captured = null;
    if (forgotten.length) forgotten = [];
    // Replacing the selected suffix with another typed character shortens
    // the displayed value too. Only a value that did not extend the typed
    // prefix is a deletion; otherwise completion would disappear every other key.
    deleting =
      value.length <= query.length &&
      value.length < displayed.length &&
      displayed.startsWith(value);
    displayed = value;
    query = value;
    applied = null;
    if (anchored) open = true;
    queued = null;
    moved = false;
    selected = null;
    failed = false;
    running = false;
    controller?.change(value);
  }

  function submit(background = false, plain = false) {
    if (composing) return;
    background = foregroundOnly(background);
    const row = rows.find((candidate) => candidate.id === selectedId);
    if (
      row &&
      (settled || row.id === CALCULATION_ID || row.id === FALLBACK_ID || (moved && local(row)))
    ) {
      void run(row, background, plain);
      return;
    }
    // Sending something behind the current tab is a deliberate choice about
    // a row the user can see; it is never deferred onto an answer they cannot.
    // Until the user aims at a row, the row on screen is the previous query's
    // typed action, whose identity carries the previous text. Queuing that id
    // would match nothing in the answer and drop the Enter.
    if (query.trim() && !background) {
      queued = moved ? (row?.id ?? "") : "";
      queuedPlain = plain;
    }
  }

  /** Puts words in the field and searches for them as typed, once the answer is in. */
  function ask(text: string, plain = false) {
    changed(text);
    displayed = text;
    queued = TYPED;
    queuedPlain = plain;
    resolveQueued();
  }

  /** ⇧Delete: a visit, or an earlier desk search, leaves the list and its
   *  store. False, at once, where the selected row is neither. */
  function forget(): boolean {
    const row = rows.find((candidate) => candidate.id === selectedId);
    const result = row?.result;
    const search =
      row?.home?.kind === "search" ? row.home.search : result ? deskSearchOf(result) : null;
    const visit =
      result &&
      (result.kind === "history" || result.kind === "search_history") &&
      result.action.type === "OpenUrl"
        ? result.action.url
        : null;
    if (!row || (!search && !(visit && profile))) return false;
    const at = rows.indexOf(row);
    const id = row.id;
    forgotten = [...forgotten, id];
    // The selection stays where it was in the list, on the row that moves up.
    const after = rows[at] ?? rows[at - 1];
    moved = !!after && after !== rows[0];
    selected = moved ? after!.id : null;
    const restore = () => {
      if (!disposed) forgotten = forgotten.filter((one) => one !== id);
    };
    const asked = search
      ? commands.homeForgetSearch(search).then((admission) => admission.accepted)
      : commands
          .historyCall(profile!, { kind: "forget", urls: [visit!] })
          .then((reply) => reply.kind === "removed");
    void asked.then((done) => {
      if (!done) restore();
      else if (!disposed && query) controller?.change(query);
    }, restore);
    return true;
  }

  async function copy() {
    const row = rows.find((candidate) => candidate.id === selectedId);
    // The search row reads the field before its answer arrives; its address
    // is the previous query's until then.
    if (!settled && row?.result?.kind === "search") return;
    const address = addressOf(row);
    if (address) await copyText(address, "copied");
  }

  async function copyText(text: string, notice: SurfaceNotice) {
    const startedIn = presentation;
    try {
      await navigator.clipboard.writeText(text);
      if (!disposed && startedIn === presentation) announce(notice);
    } catch {
      if (!disposed && startedIn === presentation) failed = true;
    }
  }

  /** Appends the offered host and selects the appended part, so the next
   *  keystroke replaces it. Never fights the typist: not while composing, not
   *  after a deletion, and not when the caret sits inside the text. */
  function applyCompletion(input: HTMLInputElement | HTMLTextAreaElement | undefined) {
    if (
      !input ||
      input !== document.activeElement ||
      deleting ||
      composing ||
      !completion ||
      answered !== query
    )
      return;
    const suffix = completionSuffix(query, completion);
    if (!suffix) return;
    if (input.value !== query) return;
    if (input.selectionStart !== query.length || input.selectionEnd !== query.length) return;
    input.value = query + suffix;
    input.setSelectionRange(query.length, query.length + suffix.length);
    applied = completion;
    displayed = input.value;
  }

  function dismiss() {
    // First press puts the list away and keeps the query; a second clears it.
    if (anchored && open) {
      open = false;
      queued = null;
      return true;
    }
    if (query) {
      changed("");
      return true;
    }
    return false;
  }

  function focused() {
    if (!open && query) controller?.change(query);
    open = true;
  }

  function blurred() {
    if (!anchored) return;
    open = false;
    queued = null;
    const active = controller?.request();
    controller?.pause();
    if (active) void commands.newtabCancel(active).catch(() => {});
  }

  function retry() {
    failed = false;
    controller?.change(query);
  }

  let listening = false;
  /** A foreground action or a capture finished what the user came for, so the
   *  next presentation starts fresh rather than resuming. */
  let fulfilled = false;
  let expiry: ReturnType<typeof setTimeout> | undefined;
  let expiresAt = 0;
  let profileId: string | null | undefined;
  /** The last answer to an empty field, shown again when the launcher resets
   *  so its home list is complete on the frame it appears. */
  let home: SearchResult[] = [];

  /** Binds the launcher to one presentation, resuming whatever it was left
   *  showing unless that has since expired. */
  function begin(next: PanelState) {
    if (context) end();
    if (profileId !== undefined && next.profile_id !== profileId) {
      home = [];
      toHome();
    } else if (expiresAt && Date.now() >= expiresAt) toHome();
    profileId = next.profile_id;
    expiresAt = 0;
    clearTimeout(expiry);
    presentation += 1;
    context = next;
    // Before the controller exists, so its first request is for the address
    // and not for an empty field that the seed immediately replaces.
    if (next.seed) seed(next.seed);
    else seededQuery = "";
    if (listening) void initialize();
  }

  /** Puts the launcher away. Native work stops now; what was typed is kept
   *  for a short while, and the reset to home happens while still hidden so
   *  the window never changes size on the frame it is shown. */
  function end() {
    presentation += 1;
    context = null;
    controller?.dispose();
    controller = undefined;
    queued = null;
    running = false;
    failed = false;
    pending = false;
    settled = false;
    clearTimeout(noticeTimer);
    notice = null;
    clearTimeout(expiry);
    if (fulfilled || !query || query === seededQuery) toHome();
    else {
      expiresAt = Date.now() + RESUME_MS;
      expiry = setTimeout(toHome, RESUME_MS);
    }
  }

  function toHome() {
    seededQuery = "";
    fulfilled = false;
    query = "";
    displayed = "";
    answered = "";
    applied = null;
    completion = null;
    results = home;
    moved = false;
    selected = null;
    error = "none";
    captured = null;
  }

  async function initialize() {
    const owner = options.tabId
      ? await commands.newtabSearchContext(options.tabId)
      : context?.window_id && context.profile_id && context.space_id
        ? {
            window_id: context.window_id,
            profile_id: context.profile_id,
            space_id: context.space_id,
            session_id: context.session_id,
          }
        : null;
    if (disposed || (!anchored && !context)) return;
    if (!owner) {
      failed = true;
      return;
    }
    profile = owner.profile_id;
    controller?.dispose();
    controller = createSearchController({
      owner,
      shortcuts: preferences.searchShortcuts,
      emptyQuery: anchored ? "skip" : "search",
      shown: { results, answered },
      send: (value, requestId) =>
        options.tabId
          ? commands.newtabSearch(value, { ...owner, request_id: requestId })
          : commands.launcherSearch(value, requestId),
      update: (snapshot) => {
        results = snapshot.results;
        if (!anchored && snapshot.settled && !snapshot.answered) home = snapshot.results;
        completion = snapshot.completion;
        answered = snapshot.answered;
        pending = snapshot.pending;
        settled = snapshot.settled;
        error = snapshot.error;
        resolveQueued();
      },
    });
    if (query && (!anchored || open)) controller.change(query);
    else if (!anchored) controller.start();
  }

  /** Called from the host's `onMount`; returns its teardown. */
  function mount() {
    const listener = events.searchChanged.listen((event) => controller?.receive(event.payload));
    void listener
      .then(() => {
        if (disposed) return;
        listening = true;
        if (anchored || context) return initialize();
      })
      .catch(() => {
        if (!disposed) failed = true;
      });

    return () => {
      disposed = true;
      clearTimeout(noticeTimer);
      clearTimeout(expiry);
      const active = controller?.request();
      if (anchored && active) void commands.newtabCancel(active).catch(() => {});
      controller?.dispose();
      void listener.then((stop) => stop()).catch(() => {});
    };
  }

  return {
    mount,
    backspace() {
      if (composing) return false;
      const next = emptyShortcutBackspace(query, preferences.searchShortcuts());
      if (next === null) return false;
      changed(next);
      return true;
    },
    get activeShortcut() {
      void query;
      return (
        controller?.activeShortcut() ??
        shortcutPrefix(query, preferences.searchShortcuts())?.shortcut ??
        null
      );
    },
    begin,
    end,
    changed,
    submit,
    ask,
    capture,
    copy,
    forget,
    activate,
    move,
    dismiss,
    focused,
    blurred,
    retry,
    applyCompletion,
    hover: (id: string) => {
      moved = true;
      selected = id;
    },
    compositionStart() {
      composing = true;
      controller?.compositionStart();
    },
    compositionEnd(value: string) {
      composing = false;
      query = value;
      controller?.compositionEnd(value);
    },
    setList(element: HTMLElement | undefined) {
      list = element;
    },
    get query() {
      return query;
    },
    /** The query the visible rows answer. Emphasis is measured against this
     *  rather than the live text, so a row's highlight never drops out for the
     *  moment between a keystroke and its answer. */
    get answered() {
      return answered;
    },
    get rows() {
      return rows;
    },
    get selectedId() {
      return selectedId;
    },
    get selectedIndex() {
      return rows.findIndex((row) => row.id === selectedId);
    },
    get open() {
      return open;
    },
    get pending() {
      return pending;
    },
    get running() {
      return running;
    },
    get captured() {
      return captured;
    },
    get notice() {
      return notice;
    },
    /** The selected row leads to an address, so it can go to a background tab
     *  or the clipboard. */
    get addressable() {
      return !!addressOf(rows.find((row) => row.id === selectedId));
    },
    /** The row a visible inline completion stands for. */
    get completedRow() {
      return completed;
    },
    /** The person has aimed at a row rather than resting on the typed one. */
    get aimed() {
      return moved;
    },
    get selectedRow() {
      return rows.find((row) => row.id === selectedId) ?? null;
    },
    get capturable() {
      return (
        !anchored &&
        !options.sitesOnly?.() &&
        !!options.onCapture &&
        !!query.trim() &&
        query !== seededQuery
      );
    },
    get failed() {
      return failed;
    },
    get error() {
      return error;
    },
    get composing() {
      return composing;
    },
    /** Nothing matched and every native provider has reported. */
    get empty() {
      return !rows.length && !pending && !!query.trim() && !failed && error === "none";
    },
  };
}
