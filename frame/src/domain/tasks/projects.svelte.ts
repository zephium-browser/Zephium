import type {
  ProjectSummary_Serialize as ProjectSummary,
  SpaceId,
  TaskCounts,
} from "$shared/ipc/bindings";
import { readOverview, type Refusal } from "./transport";
import { coalesce, watchSystem } from "./system";
import { localDay } from "./day";

/** Done share of a project's settled work; cancelled tasks count in neither. */
export function progress(summary: ProjectSummary): number {
  const total = summary.open + summary.done;
  return total === 0 ? 0 : summary.done / total;
}

/**
 * The profile's projects with their counts and the task totals, as Rust's overview tells
 * them, read again when native says projects, tasks or areas changed.
 */
export class ProjectsSession {
  readonly profile: string;
  projects = $state.raw<ProjectSummary[]>([]);
  counts = $state.raw<TaskCounts | null>(null);
  loading = $state(false);
  error = $state<Refusal | null>(null);
  #today: () => string;
  #generation = 0;
  #stop: (() => void) | null = null;
  #active = false;
  #refresh = coalesce(() => this.#read());

  constructor(profile: string, today: () => string = localDay) {
    this.profile = profile;
    this.#today = today;
  }

  /** A project by id, trashed ones included only while Rust still lists them. */
  find(id: string): ProjectSummary | undefined {
    return this.projects.find((one) => one.project.id === id);
  }

  inArea(area: SpaceId): ProjectSummary[] {
    return this.projects.filter((one) => one.project.area === area && !one.project.trashed);
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stop = await watchSystem(
      this.profile,
      ["projects", "tasks", "areas"],
      () => void this.refresh(),
    );
    if (!this.#active) {
      stop();
      return;
    }
    this.#stop = stop;
    await this.refresh();
  }

  refresh(): Promise<void> {
    return this.#active ? this.#refresh() : Promise.resolve();
  }

  async #read() {
    const generation = ++this.#generation;
    this.loading = true;
    const read = await readOverview(this.profile, this.#today());
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (!read.ok) {
      this.error = read.error;
      return;
    }
    this.error = null;
    this.projects = read.value.projects;
    this.counts = read.value.counts;
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    this.#stop?.();
    this.#stop = null;
  }
}
