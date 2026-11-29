import { preferences } from "$domain/preferences";
import { settle } from "$domain/operations";
import { commands, type InstalledAgentV1 } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";

const KEY = "notice.desk-intro";
type Mode = "home" | "classic";

let pending = $state(false);
let presenting = $state(false);
let replaying = $state(false);
let index = $state(0);
let choice = $state<Mode>("home");
let failed = $state(false);
let busy = $state(false);
let cardFailed = $state(false);
let cardBusy = $state(false);
let momentAgents = $state.raw<readonly InstalledAgentV1[] | null>(null);
let found: readonly InstalledAgentV1[] = [];
let requested = false;
let stop: (() => void) | undefined;
let generation = 0;
let acknowledge: () => void = () => {};

export const due = () => pending;
export const active = () => pending || presenting || replaying;
export const moment = () => index;
export const mode = () => choice;
export const error = () => failed;
export const saving = () => busy;
export const offerFailed = () => cardFailed;
export const offerBusy = () => cardBusy;
export const agents = () => momentAgents ?? [];

export async function init(onacknowledge: () => void) {
  const current = ++generation;
  acknowledge = onacknowledge;
  let changed = false;
  const listen = await events.uiCommand
    .listen(({ payload }) => {
      if (current !== generation || payload !== `preference.${KEY}=done`) return;
      changed = true;
      pending = false;
    })
    .catch(() => undefined);
  if (current !== generation) {
    listen?.();
    return;
  }
  stop = listen;
  const result = await observe(commands.settingGet(KEY), 2000);
  if (current === generation && !changed && !presenting && !replaying) {
    pending = result.state === "received" && result.value === "pending";
  }
}

export function prepareAgents() {
  if (requested || !preferences.aiEnabled()) return;
  requested = true;
  const current = generation;
  void commands
    .agentsInstalled()
    .then((agents) => {
      if (current === generation) found = agents;
    })
    .catch(() => {});
}

function record() {
  if (!pending) return;
  pending = false;
  void commands.settingSet(KEY, "done").catch(() => {});
  acknowledge();
}

export function visible() {
  if (!pending || replaying) return;
  presenting = true;
  record();
}

export function skip() {
  if (!replaying) record();
  presenting = replaying = false;
  resetMoment();
}

export function dismiss() {
  record();
}

export function fieldSubmitted() {
  if (active()) skip();
}

function resetMoment() {
  index = 0;
  choice = preferences.value("home.mode") === "classic" ? "classic" : "home";
  momentAgents = null;
  failed = false;
}

export function replay() {
  resetMoment();
  replaying = !pending;
}

export function next() {
  if (busy || index >= 2) return;
  index++;
  if (index === 1) momentAgents ??= preferences.aiEnabled() ? found : [];
}

export function back() {
  if (busy || index === 0) return;
  index--;
  failed = false;
}

export function choose(mode: Mode) {
  if (busy) return;
  choice = mode;
  failed = false;
}

async function setMode(mode: Mode) {
  if (preferences.value("home.mode") === mode) return true;
  const deadline = performance.now() + 2000;
  const saved = await settle(commands.settingSet("home.mode", mode), 2000);
  if (saved.outcome !== "applied" && saved.outcome !== "no_op") return false;
  if (preferences.value("home.mode") === mode) return true;
  let stop = () => {};
  const changed = new Promise<void>((resolve) => {
    stop = $effect.root(() => {
      $effect(() => {
        if (preferences.value("home.mode") === mode) resolve();
      });
    });
  });
  try {
    return (await observe(changed, deadline - performance.now())).state === "received";
  } finally {
    stop();
  }
}

export async function finish() {
  if (busy) return;
  if (choice === "home") {
    skip();
    return;
  }
  busy = true;
  failed = false;
  const at = generation;
  if ((await setMode("classic").catch(() => false)) && at === generation) skip();
  else if (at === generation) failed = true;
  if (at === generation) busy = false;
}

export async function open(plain: boolean) {
  if (cardBusy) return;
  cardBusy = true;
  cardFailed = false;
  const at = generation;
  if (!plain || (await setMode("home"))) {
    const opened = await settle(commands.tabsOpen());
    if (at === generation && opened.outcome !== "applied") cardFailed = true;
  } else if (at === generation) cardFailed = true;
  if (at === generation) cardBusy = false;
}

export function dispose() {
  generation++;
  stop?.();
  stop = undefined;
  pending = presenting = replaying = busy = cardBusy = cardFailed = requested = false;
  found = [];
  resetMoment();
}
