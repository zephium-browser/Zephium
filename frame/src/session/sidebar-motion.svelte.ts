import { duration, easing, reducedMotion } from "$shared/lib/motion";

/**
 * The sliding sidebar panel's explicit, interruptible motion state machine.
 *
 * The panel itself is moved by the browser compositor through the inline
 * `translate3d` this machine samples every frame; native `CardMotion`/`Slide`
 * read the same CSS tokens (`--motion-sidebar-open`, `--motion-sidebar-close`,
 * `--ease-sidebar`) so the cut and the content pane travel on the same curve
 * and duration. Every trigger — toggle, shortcut, hover peek — feeds the same
 * `open()`/`close()` transitions, and a reversal starts from the exact
 * openness currently on screen.
 */
export type SidebarPhase = "closed" | "opening" | "open" | "closing";

export interface SidebarSample {
  phase: SidebarPhase;
  /** Eased openness: 0 fully tucked away, 1 fully in view. */
  progress: number;
}

export interface MotionTiming {
  open: number;
  close: number;
  reduced: number;
  ease: (t: number) => number;
}

export interface MotionClock {
  now(): number;
  request(callback: (time: number) => void): number;
  cancel(id: number): void;
}

/** Evaluates a CSS `cubic-bezier(x1, y1, x2, y2)` the way a browser does. */
export function parseCubicBezier(definition: string): (t: number) => number {
  const match = /cubic-bezier\(\s*([^)]+)\)/u.exec(definition);
  if (!match) return (t) => t;
  const body = match[1];
  if (!body) return (t) => t;
  const points = body.split(",").map((part) => Number.parseFloat(part.trim()));
  if (points.length !== 4 || points.some((value) => !Number.isFinite(value))) return (t) => t;
  const [x1 = 0, y1 = 0, x2 = 0, y2 = 0] = points;
  const component = (s: number, a: number, b: number) => {
    const inverse = 1 - s;
    return 3 * inverse * inverse * s * a + 3 * inverse * s * s * b + s * s * s;
  };
  const slope = (s: number, a: number, b: number) => {
    const inverse = 1 - s;
    return 3 * inverse * inverse * a + 6 * inverse * s * (b - a) + 3 * s * s * (1 - b);
  };
  return (t: number) => {
    if (!Number.isFinite(t) || t <= 0) return 0;
    if (t >= 1) return 1;
    let s = t;
    for (let i = 0; i < 8; i++) {
      const error = component(s, x1, x2) - t;
      if (Math.abs(error) < 1e-6) return component(s, y1, y2);
      const derivative = slope(s, x1, x2);
      if (Math.abs(derivative) < 1e-6) break;
      s -= error / derivative;
    }
    let low = 0;
    let high = 1;
    s = t;
    for (let i = 0; i < 32; i++) {
      const x = component(s, x1, x2);
      if (Math.abs(x - t) < 1e-6) break;
      if (x < t) low = s;
      else high = s;
      s = (low + high) / 2;
    }
    return component(s, y1, y2);
  };
}

const tokenTiming = (): MotionTiming => ({
  open: duration("sidebar-open"),
  close: duration("sidebar-close"),
  reduced: Math.min(100, duration("sidebar-reduced")),
  ease: parseCubicBezier(easing("sidebar")),
});

const browserClock: MotionClock = {
  now: () => performance.now(),
  request: (callback) => requestAnimationFrame(callback),
  cancel: (id) => cancelAnimationFrame(id),
};

export class SidebarMotion {
  private phase: SidebarPhase = "closed";
  private value = 0;
  private from = 0;
  private to = 0;
  private started = 0;
  private span = 1;
  private frame = 0;
  private linear = false;

  constructor(
    private readonly clock: MotionClock,
    private readonly timing: () => MotionTiming,
    private readonly reduced: () => boolean,
    private readonly publish: (sample: SidebarSample) => void = () => {},
  ) {}

  sample(): SidebarSample {
    return { phase: this.phase, progress: this.value };
  }

  /** Opens from wherever the panel is right now. */
  open(): void {
    this.travel(1);
  }

  /** Closes from wherever the panel is right now. */
  close(): void {
    this.travel(0);
  }

  /** Jumps to a rest position without animating (startup, layout switch). */
  snap(open: boolean): void {
    this.cancel();
    this.value = open ? 1 : 0;
    this.from = this.value;
    this.to = this.value;
    this.phase = open ? "open" : "closed";
    this.publish(this.sample());
  }

  private cancel() {
    if (this.frame) {
      this.clock.cancel(this.frame);
      this.frame = 0;
    }
  }

  private travel(target: 0 | 1): void {
    if (target === 1 && (this.phase === "open" || this.phase === "opening")) return;
    if (target === 0 && (this.phase === "closed" || this.phase === "closing")) return;
    const timing = this.timing();
    const reduced = this.reduced();
    const base = reduced ? timing.reduced : target === 1 ? timing.open : timing.close;
    const remaining = Math.abs(target - this.value);
    // A reversal from a part-way position keeps the speed of a full glide,
    // so only the distance left to travel is timed.
    this.span = Math.max(1, Math.round(base * Math.max(remaining, 0.08)));
    this.from = this.value;
    this.to = target;
    this.linear = reduced;
    this.started = this.clock.now();
    this.phase = target === 1 ? "opening" : "closing";
    this.publish(this.sample());
    this.cancel();
    this.frame = this.clock.request((time) => this.step(time));
  }

  /** Advances the machine to `now`. Public so tests can step it deterministically. */
  step(now: number): void {
    this.frame = 0;
    if (this.phase !== "opening" && this.phase !== "closing") return;
    const t = Math.min(1, Math.max(0, (now - this.started) / this.span));
    const eased = this.linear ? t : this.timing().ease(t);
    this.value = this.from + (this.to - this.from) * eased;
    if (t >= 1) {
      this.value = this.to;
      this.phase = this.to === 1 ? "open" : "closed";
      this.publish(this.sample());
      return;
    }
    this.publish(this.sample());
    this.frame = this.clock.request((time) => this.step(time));
  }
}

// Raw state is only reactive on reassignment, so publishing replaces the
// whole snapshot object rather than mutating its fields.
let sample = $state.raw<SidebarSample>({ phase: "closed", progress: 0 });
const machine = new SidebarMotion(browserClock, tokenTiming, reducedMotion, (next) => {
  sample = next;
});

export const sidebarCardProgress = () => sample.progress;
export const sidebarCardOpen = () => machine.open();
export const sidebarCardClose = () => machine.close();
export const sidebarCardSnap = (open: boolean) => machine.snap(open);
