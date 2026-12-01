import type { WorkPaneRect } from "$shared/ipc/bindings";
import { layout } from "$domain/layout";
import { tabs } from "$domain/tabs";
import { workPane } from "$domain/work-pane";

/**
 * The engine's own results page, shown live inside its moment while the
 * engine asks the person to choose (its consent page, or its check that they
 * are a person). The page is the search's results tab, which native keeps
 * open for it; native lays it over the hole the moment measures, and goes on
 * reading the map by itself once that page shows the results.
 */
export class EngineWell {
  /** The search whose page was asked for, and the tab it was asked over. */
  private asked = $state.raw<{ search: string; tab: string } | null>(null);
  /** Native would not show it: the moment says so rather than waiting. */
  refused = $state.raw<string | null>(null);
  private pending = false;

  constructor(private readonly desk: () => string | null) {
    void layout.init();
  }

  /** The search's results tab, while native lists it. */
  tab(search: string): string | null {
    return (
      tabs.tabs().find((tab) => tab.search?.id === search && tab.search.results && tab.url)?.id ??
      null
    );
  }

  /** Native presents the search's page over its hole now. */
  shown(search: string): boolean {
    const hole = layout.workPane();
    const asked = this.asked;
    return !!hole?.presented && asked?.search === search && hole.tab === asked.tab;
  }

  /**
   * Lays the search's page over `rect`, in window space; null takes it down.
   * False while native is still showing it: the caller asks again next frame.
   */
  place(search: string, rect: WorkPaneRect | null): boolean {
    const desk = this.desk();
    const tab = rect && desk ? this.tab(search) : null;
    const asked = this.asked;
    if (!rect || !desk || !tab) {
      if (asked?.search !== search) return true;
      if (this.pending) return false;
      this.hide();
      return true;
    }
    const hole = layout.workPane();
    if (asked?.search === search && asked.tab === tab && (this.pending || hole?.tab === tab)) {
      if (hole?.tab !== tab) return false;
      workPane.setRect(rect, hole.generation);
      return true;
    }
    // Asked for the first time, or native took it down meanwhile: asked again.
    if (this.refused === search) return true;
    this.asked = { search, tab };
    this.pending = true;
    const refuse = () => {
      if (this.asked?.tab === tab) this.asked = null;
      this.refused = search;
    };
    void workPane.show(desk, { kind: "tab", id: tab }, rect).then((done) => {
      this.pending = false;
      if (done.outcome === "rejected" || done.outcome === "failed") return refuse();
      // Taken away while native was still laying it.
      const now = layout.workPane();
      if (this.asked?.tab !== tab && now?.tab === tab) void workPane.hide(now.generation);
    }, refuse);
    return true;
  }

  /** The person asked for the page again after native refused it. */
  again(search: string) {
    if (this.refused === search) this.refused = null;
  }

  /** The moment went away: its page goes too, even while native is still laying it. */
  drop(search: string) {
    if (this.asked?.search === search) this.hide();
  }

  private hide() {
    const asked = this.asked;
    this.asked = null;
    const hole = layout.workPane();
    if (asked && hole?.tab === asked.tab) void workPane.hide(hole.generation);
  }

  dispose() {
    this.hide();
  }
}
