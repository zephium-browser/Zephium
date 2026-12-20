import * as m from "$shared/i18n/messages";
import {
  commands,
  type AutofillPickOutcome,
  type AutofillPromptView,
  type AutofillRectView,
  type AutofillSuggestionsView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

let currentPrompt = $state<AutofillPromptView | null>(null);
let currentIndicator = $state<string | null>(null);
let currentSuggestions = $state<AutofillSuggestionsView | null>(null);
let currentNotice = $state<{ message: string; rect: AutofillRectView } | null>(null);
let stops: Array<() => void> = [];
let picking = false;
let noticeTimer: ReturnType<typeof setTimeout> | null = null;

const NOTICE_MS = 4000;

function noticeFor(outcome: Exclude<AutofillPickOutcome, "filled">): string {
  if (outcome === "stale") return m.autofill_pick_stale();
  if (outcome === "rejected") return m.autofill_pick_rejected();
  return m.autofill_pick_failed();
}

function setNotice(message: string | null, rect: AutofillRectView) {
  if (noticeTimer) clearTimeout(noticeTimer);
  noticeTimer = null;
  currentNotice = message ? { message, rect } : null;
  if (message) {
    noticeTimer = setTimeout(() => {
      currentNotice = null;
      noticeTimer = null;
    }, NOTICE_MS);
  }
}

export const autofill = {
  prompt: () => currentPrompt,
  indicator: () => currentIndicator,
  suggestions: () => currentSuggestions,
  notice: () => currentNotice,

  init() {
    this.dispose();
    let active = true;
    void events.autofillPromptChanged
      .listen(({ payload }) => {
        currentPrompt = payload.prompt;
        currentIndicator = payload.indicator;
      })
      .then((unlisten) => {
        if (active) stops.push(unlisten);
        else unlisten();
      });
    void events.autofillSuggestionsChanged
      .listen(({ payload }) => {
        currentSuggestions = payload.suggestions;
        if (payload.suggestions) currentNotice = null;
      })
      .then((unlisten) => {
        if (active) stops.push(unlisten);
        else unlisten();
      });
    return () => {
      active = false;
      this.dispose();
    };
  },

  dispose() {
    for (const stop of stops) stop();
    stops = [];
  },

  async acceptPrompt(username: string | null, nickname: string | null) {
    const ok = await commands.autofillPromptAccept({ username, nickname });
    if (ok) {
      currentPrompt = null;
      currentIndicator = null;
    }
    return ok;
  },

  async dismissPrompt() {
    currentPrompt = null;
    await commands.autofillPromptDismiss();
  },

  async reopenPrompt() {
    await commands.autofillPromptReopen();
  },

  async neverForSite() {
    currentPrompt = null;
    currentIndicator = null;
    await commands.autofillPromptNever();
  },

  /**
   * Fills the focused field from `itemId`. The list stays on screen until the
   * native side reports the real outcome: a transient failure keeps it (with a
   * notice) so the pick can be retried; only a settled fill or a stale page
   * closes it.
   */
  async pickSuggestion(itemId: string): Promise<AutofillPickOutcome | null> {
    const current = currentSuggestions;
    if (!current || picking) return null;
    picking = true;
    let outcome: AutofillPickOutcome;
    try {
      outcome = await commands.autofillSuggestionPick(itemId, current.generation);
    } catch {
      outcome = "failed";
    } finally {
      picking = false;
    }
    if (outcome === "filled") {
      if (currentSuggestions?.generation === current.generation) currentSuggestions = null;
      setNotice(null, current.rect);
    } else if (outcome === "stale") {
      if (currentSuggestions?.generation === current.generation) currentSuggestions = null;
      setNotice(noticeFor(outcome), current.rect);
    } else {
      setNotice(noticeFor(outcome), current.rect);
    }
    return outcome;
  },

  async dismissSuggestions() {
    if (!currentSuggestions) return;
    currentSuggestions = null;
    setNotice(null, { x: null, y: null, width: null, height: null });
    await commands.autofillSuggestionsDismiss();
  },
};
