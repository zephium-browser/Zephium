import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
export {
  ROUTINE_WORK_AGENT_GRANT as AGENT_GRANT,
  ROUTINE_WORK_AGENT_LIMITS as AGENT_LIMITS,
} from "$shared/ipc/work-constants";

const identity = (value: string) => /^[0-7][0-9A-HJKMNP-TV-Z]{25}$/u.test(value);
export function validRevision(value: string): boolean {
  return /^[1-9][0-9]{0,19}$/u.test(value) && BigInt(value) <= 9_223_372_036_854_775_807n;
}
export function newerRevision(next: string, previous: string): boolean {
  return validRevision(next) && validRevision(previous) && BigInt(next) > BigInt(previous);
}

/** Correlation only. Rust mints every durable entity and all execution authority. */
export function commandId(): string {
  let bits = BigInt(Date.now());
  for (const byte of crypto.getRandomValues(new Uint8Array(10))) bits = (bits << 8n) | BigInt(byte);
  const alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
  let result = "";
  for (let i = 0; i < 26; i++) {
    result = alphabet[Number(bits & 31n)] + result;
    bits >>= 5n;
  }
  return result;
}

/**
 * Every runtime change advances the work's revision, so one revision read
 * twice is the same projection; only which runs this launch left behind is
 * this process's own view and is compared too.
 */
export function sameProjection(
  current: WorkRuntimeProjection | null,
  next: WorkRuntimeProjection,
): boolean {
  return (
    !!current &&
    current.work.id === next.work.id &&
    current.work.revision === next.work.revision &&
    current.interrupted.length === next.interrupted.length &&
    current.interrupted.every((id, index) => id === next.interrupted[index])
  );
}

/** Transport admission, not an alternative domain validator or scheduler. */
export function admitProjection(
  projection: WorkRuntimeProjection,
  profile: string,
  work: string,
  current: WorkRuntimeProjection | null,
): boolean {
  if (
    projection.version !== 1 ||
    projection.work.schema_version !== 2 ||
    projection.work.profile !== profile ||
    projection.work.id !== work ||
    !identity(work) ||
    !validRevision(projection.work.revision) ||
    projection.executions.length > 16 ||
    projection.work.questions.length > 32 ||
    (projection.work.plan?.draft.nodes.length ?? 0) > 64
  )
    return false;
  return (
    !current ||
    current.work.id !== work ||
    projection.work.revision === current.work.revision ||
    newerRevision(projection.work.revision, current.work.revision)
  );
}
