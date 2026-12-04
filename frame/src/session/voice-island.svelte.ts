/** Whether the voice island is up. The desk reads it to step its own island
 *  aside while you speak, so the two never stand in the same place. */
let shown = $state(false);

export const voiceIslandShown = () => shown;

export function setVoiceIslandShown(value: boolean) {
  shown = value;
}
