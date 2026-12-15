import { commands, type WorkEnvironmentReference } from "$shared/ipc/bindings";
import type { WorkEnvironmentSession } from "$domain/work-environment";
import { parseLinkAddress } from "$shared/lib/link-address";
import { defaultSize, type CanvasItem, type CanvasPosition } from "../canvas-model";
import { elementFor } from "../organize";

// WorkEnvironmentEdit::Add validates the serialized URL in bytes.
export const WORK_LINK_URL_LIMIT = 4096;

function linkReference(raw: string): WorkEnvironmentReference | null {
  if (raw.length > WORK_LINK_URL_LIMIT) return null;
  const url = parseLinkAddress(raw)?.url;
  if (
    !url ||
    url.protocol !== "https:" ||
    url.username ||
    url.password ||
    url.href.includes("#") ||
    url.href.length > WORK_LINK_URL_LIMIT
  )
    return null;
  const title = url.host.replace(/^www\./u, "");
  return title && title.length <= 512 ? { kind: "link", url: url.href, title } : null;
}

/** A path may itself contain spaces. Only its outer boundaries separate it from the request. */
export function appendDroppedFile(draft: string, path: string): string {
  if (!path.trim()) return draft;
  for (let at = draft.indexOf(path); at >= 0; at = draft.indexOf(path, at + 1)) {
    const end = at + path.length;
    if (
      (at === 0 || /\s/u.test(draft.charAt(at - 1))) &&
      (end === draft.length || /\s/u.test(draft.charAt(end)))
    )
      return draft;
  }
  return !draft || /\s$/u.test(draft) ? draft + path : `${draft} ${path}`;
}

type Deps = {
  session: () => WorkEnvironmentSession;
  /** Something else is in flight: nothing new is placed meanwhile. */
  busy: () => boolean;
  /**
   * Where the new element `id`, of `size`, stands, by its centre: where it
   * was dropped unless that is on a run, else free room in the middle of the view.
   */
  spot: (
    at: CanvasPosition | null,
    size: { width: number; height: number },
    id: string,
  ) => CanvasPosition | null;
  /** Where a window point lands on the canvas. */
  at: (x: number, y: number) => CanvasPosition | null;
  /** A dropped file: its path joins the request, so the run asks for its folder in place. */
  file?: (path: string) => void;
};

/**
 * The person's own things put on the canvas: an element added and stood
 * where they dropped it, or in the middle; folders the application admits
 * first; pasted links.
 */
export class CanvasPlacing {
  folderPending = $state(false);
  #refusal = $state.raw<{
    kind: "folder" | "link";
    current: () => boolean;
    link?: WorkEnvironmentReference;
  } | null>(null);
  #notice: ReturnType<typeof setTimeout> | undefined;
  #paste = 0;
  readonly #deps: Deps;
  #lifetime = 0;

  constructor(deps: Deps) {
    this.#deps = deps;
  }

  get refused() {
    return this.#refusal?.current() ? this.#refusal.kind : null;
  }

  #captureCanvas() {
    const lifetime = this.#lifetime;
    const session = this.#deps.session();
    const current = session.captureWork();
    return () =>
      lifetime === this.#lifetime &&
      session === this.#deps.session() &&
      !session.loading &&
      current();
  }

  /** Adds an element and stands it where the person put it, or in free room in the middle. */
  async place(
    reference: WorkEnvironmentReference,
    type: CanvasItem["type"],
    at: CanvasPosition | null,
    /** Its own size when it knows it; else its kind's. */
    sized?: { width: number; height: number },
  ): Promise<boolean> {
    const session = this.#deps.session();
    if (session.snapshot && elementFor(session.snapshot, reference)) return true;
    const here = this.#captureCanvas();
    if (!(await session.flushView()) || !here()) return false;
    if (!(await session.edit({ kind: "add", reference, area: null })) || !here()) return false;
    const current = session.snapshot;
    const element = current ? elementFor(current, reference) : undefined;
    if (!current || !element) return true;
    const size =
      sized ?? defaultSize({ id: element.id, title: "", kind: "", detail: "", status: "", type });
    const point = this.#deps.spot(at, size, element.id);
    if (!point) return true;
    session.checkpoint({
      ...current.view,
      placements: [
        ...current.view.placements.filter((place) => place.element !== element.id),
        {
          element: element.id,
          x: Math.round(point.x - size.width / 2),
          y: Math.round(point.y - size.height / 2),
          ...size,
        },
      ],
    });
    return true;
  }

  /** One quiet line, and it goes away on its own. */
  #refuse(kind: "folder" | "link", link?: WorkEnvironmentReference) {
    this.#refusal = { kind, current: this.#captureCanvas(), link };
    clearTimeout(this.#notice);
    this.#notice = setTimeout(() => (this.#refusal = null), 6000);
  }

  /**
   * A folder becomes a card only after the application admits its path. A
   * file among dropped paths is not a refusal a person needs to hear about.
   */
  async addFolder(path: string, at?: CanvasPosition | null, dropped = false): Promise<boolean> {
    if (this.folderPending || this.#deps.busy()) return false;
    this.folderPending = true;
    try {
      const here = this.#captureCanvas();
      const profile = this.#deps.session().profile;
      const admitted = await commands.workAdmitFolder(profile, path).catch(() => null);
      if (!here()) return false;
      if (admitted?.status !== "ok" || admitted.data.kind !== "admitted") {
        const file =
          admitted?.status === "ok" &&
          admitted.data.kind === "refused" &&
          admitted.data.not_a_folder;
        if (dropped && file) this.#deps.file?.(path);
        else this.#refuse("folder");
        return false;
      }
      return await this.#placeFolder(admitted.data, at ?? null);
    } finally {
      this.folderPending = false;
    }
  }

  #placeFolder(folder: { path: string; name: string }, at: CanvasPosition | null) {
    return this.place({ kind: "folder", path: folder.path, name: folder.name }, "folder", at);
  }

  /** The native folder picker; a cancelled choice says nothing. Whether one was placed. */
  async chooseFolder(): Promise<boolean> {
    if (this.folderPending || this.#deps.busy()) return false;
    this.folderPending = true;
    try {
      const here = this.#captureCanvas();
      const chosen = await commands.workPickFolder(this.#deps.session().profile).catch(() => null);
      if (!here() || chosen?.status !== "ok" || !chosen.data) return false;
      if (chosen.data.kind !== "admitted") {
        this.#refuse("folder");
        return false;
      }
      return await this.#placeFolder(chosen.data, null);
    } finally {
      this.folderPending = false;
    }
  }

  /** Shows an admitted folder, or a file inside one, where it lives. */
  reveal(path: string) {
    void commands.workRevealPath(this.#deps.session().profile, path).catch(() => null);
  }

  /** A pasted link becomes a card of its own; it opens in the pane, like a source. */
  async addLink(raw: string): Promise<boolean> {
    const link = linkReference(raw);
    if (!link || this.#deps.busy()) return false;
    return this.place(link, "link", null);
  }

  /** Only claim a single explicit link. The edit still goes through Work's URL checks. */
  async pasteLink(event: ClipboardEvent) {
    const data = event.clipboardData;
    if (!data || data.files.length || this.#deps.busy()) return;
    const text = data.getData("text/plain").trim();
    if (text.length > WORK_LINK_URL_LIMIT || !/^https:\/\/\S+$/iu.test(text)) return;
    const link = linkReference(text);
    if (!link) return;
    event.preventDefault();
    const request = ++this.#paste;
    const here = this.#captureCanvas();
    const placed = await this.place(link, "link", null).catch(() => false);
    if (request !== this.#paste || !here()) return;
    if (!placed) this.#refuse("link", link);
    else if (this.refused === "link") this.#refusal = null;
  }

  /**
   * Finder drops: the application hands the frame the dropped paths and the
   * drop point in CSS pixels. Granted folders land where they were dropped; a
   * file's path joins the request being written.
   */
  listen(): () => void {
    // A replay can confirm the add after the original reply was lost.
    $effect(() => {
      const refusal = this.#refusal;
      if (!refusal?.link || !refusal.current()) return;
      const snapshot = this.#deps.session().snapshot;
      if (snapshot && elementFor(snapshot, refusal.link)) this.#refusal = null;
    });
    const dropped = (event: Event) => {
      const detail = (event as CustomEvent<{ paths?: unknown; x?: unknown; y?: unknown }>).detail;
      const paths = Array.isArray(detail?.paths)
        ? detail.paths.filter((path): path is string => typeof path === "string")
        : [];
      if (!paths.length) return;
      const at =
        typeof detail?.x === "number" && typeof detail?.y === "number"
          ? this.#deps.at(detail.x, detail.y)
          : null;
      void this.#drop(paths.slice(0, 8), at);
    };
    window.addEventListener("zephium:work-paths-dropped", dropped);
    return () => {
      this.#lifetime++;
      window.removeEventListener("zephium:work-paths-dropped", dropped);
      this.#refusal = null;
      clearTimeout(this.#notice);
    };
  }

  async #drop(paths: readonly string[], at: CanvasPosition | null) {
    const here = this.#captureCanvas();
    let index = 0;
    for (const path of paths) {
      if (!here()) return;
      const placed = await this.addFolder(
        path,
        at ? { x: at.x + index * 24, y: at.y + index * 24 } : null,
        true,
      );
      if (placed) index += 1;
    }
  }
}
