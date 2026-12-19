import type {
  FocusDayView,
  SiteTimeView,
  TimeBucketView,
  TimeCall,
  TimeResponse,
} from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";
import { everyWhileVisible } from "$shared/lib/visible-interval";
import { currentPeriod, reportCall, shiftPeriod, type Period, type Span } from "./time-model";

const RESPONSE_DEADLINE_MS = 8000;
/** Native writes what it counted once a minute, so reading more often than
 *  that would only redraw the same figures. */
const REFRESH_MS = 60_000;

export interface Report {
  buckets: TimeBucketView[];
  previous: TimeBucketView;
  sites: SiteTimeView[];
}

async function call(profile: string, request: TimeCall): Promise<TimeResponse | null> {
  const answer = await observe(commands.timeCall(profile, request), RESPONSE_DEADLINE_MS);
  return answer.state === "received" ? answer.value : null;
}

/** Time for one surface: the period it shows, optionally one site, and that
 *  period's focus. Refreshes while the surface is shown and visible. */
export class TimeSession {
  readonly profile: string;
  period = $state<Period>(currentPeriod("day"));
  site = $state<string | null>(null);
  report = $state.raw<Report | null>(null);
  /** The whole period, kept while one site is in view. */
  overview = $state.raw<Report | null>(null);
  focus = $state.raw<FocusDayView[]>([]);
  /** The clock the shown period is read at, refreshed with each report so an
   *  open surface follows the hour instead of the moment it was opened. */
  now = $state(Date.now());
  loading = $state(false);
  failed = $state(false);

  private request = 0;
  private stopTimer: (() => void) | undefined;
  /** Whether the shown period is the one happening now, and so follows the
   *  clock into the next day or week. A period the reader chose stays put. */
  private following = true;
  /** What the held figures were read for. A new period or site must not show
   *  them while its read runs, nor keep them if it fails. */
  private readPeriod = "";
  private readSite: string | null = null;

  constructor(profile: string, span: Span = "day") {
    this.profile = profile;
    this.period = currentPeriod(span);
  }

  private go(period: Period) {
    this.period = period;
    this.following = period.start === currentPeriod(period.span).start;
  }

  /** True while the period is the one happening now. */
  get current() {
    const now = currentPeriod(this.period.span);
    return now.start === this.period.start;
  }

  start() {
    void this.refresh();
    this.stopTimer?.();
    this.stopTimer = everyWhileVisible(REFRESH_MS, () => void this.refresh());
  }

  stop() {
    this.request += 1;
    this.stopTimer?.();
    this.stopTimer = undefined;
  }

  show(span: Span) {
    if (span === this.period.span) return;
    this.go(currentPeriod(span));
    this.site = null;
    void this.refresh();
  }

  /** Shows a given period, such as one day picked from a week. */
  view(period: Period) {
    if (period.start > currentPeriod(period.span).start) return;
    this.go(period);
    this.site = null;
    void this.refresh();
  }

  shift(by: number) {
    const next = shiftPeriod(this.period, by);
    if (next.start > currentPeriod(next.span).start) return;
    this.go(next);
    void this.refresh();
  }

  today() {
    this.go(currentPeriod(this.period.span));
    void this.refresh();
  }

  select(site: string | null) {
    if (site === this.site) return;
    this.site = site;
    void this.refresh();
  }

  async refresh() {
    // Midnight (or a new week) while a current period is shown moves it on;
    // a period the reader chose is left where it was put.
    const current = currentPeriod(this.period.span);
    if (this.following && this.period.start !== current.start) this.period = current;
    const request = ++this.request;
    const period = this.period;
    const site = this.site;
    const periodKey = `${period.span}:${period.start}`;
    if (this.readPeriod !== periodKey) {
      this.readPeriod = periodKey;
      this.readSite = site;
      this.overview = null;
      this.report = null;
      this.focus = [];
      this.failed = false;
    } else if (this.readSite !== site) {
      this.readSite = site;
      this.report = null;
    }
    this.loading = true;
    const days = period.span === "day" ? 1 : 7;
    const [overview, focused, narrowed] = await Promise.all([
      call(this.profile, reportCall(period)),
      call(this.profile, { kind: "focus_days", from_day: period.start, days }),
      site === null ? Promise.resolve(null) : call(this.profile, reportCall(period, site)),
    ]);
    if (request !== this.request) return;
    this.loading = false;
    if (overview?.kind !== "report" || (site !== null && narrowed?.kind !== "report")) {
      this.failed = true;
      return;
    }
    this.failed = false;
    this.overview = overview;
    this.report = narrowed?.kind === "report" ? narrowed : site === null ? overview : null;
    // A failed focus read keeps the days already shown; only a new period clears them.
    if (focused?.kind === "focus_days") this.focus = focused.days;
    this.now = Date.now();
  }
}
