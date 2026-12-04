import type { VoiceProblem } from "$domain/voice";
import * as m from "$shared/i18n/messages";
import { IS_MAC } from "$shared/platform";

/** One calm line for a take that ended without words. */
export function problemLine(problem: VoiceProblem): string {
  switch (problem) {
    case "microphone_denied":
      return m.voice_problem_microphone();
    case "recognition_denied":
      return m.voice_problem_recognition();
    case "dictation_off":
      return m.voice_problem_dictation_off();
    case "no_microphone":
      return m.voice_problem_no_microphone();
    case "language_unavailable":
      return m.voice_problem_language();
    case "no_engine":
      return IS_MAC ? m.voice_problem_no_engine_mac() : m.voice_problem_no_engine();
    case "too_long":
    case "audio_too_long":
      return m.voice_problem_too_long();
    case "nothing_heard":
      return m.voice_problem_nothing();
    default:
      return m.voice_problem_unavailable();
  }
}
