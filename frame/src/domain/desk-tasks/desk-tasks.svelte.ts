import type { DeskTask } from "./model";

type Scope = { profile: string; space: string; desk: string };
const empty: readonly DeskTask[] = Object.freeze([]);

export class DeskTasks {
  scope = $state.raw<Scope | null>(null);
  readonly rows = empty;
  readonly needsYou: number = 0;

  follow(scope: Scope | null): void {
    this.scope = scope;
  }

  stop(): void {
    this.scope = null;
  }

  async create(_input: {
    title: string;
    select?: boolean;
  }): Promise<{ area: string; task: string } | null> {
    return null;
  }

  async rename(_area: string, _title: string): Promise<boolean> {
    return false;
  }

  async complete(_area: string, _done: boolean): Promise<boolean> {
    return false;
  }

  async waiting(_area: string, _on: boolean): Promise<boolean> {
    return false;
  }

  async remove(_area: string): Promise<boolean> {
    return false;
  }

  async putAwayDone(): Promise<boolean> {
    return false;
  }

  seen(_area: string): void {}
}

export const deskTasks = new DeskTasks();
