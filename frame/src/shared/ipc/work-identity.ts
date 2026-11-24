import type { WorkCommandId, WorkRevision } from "./bindings";

export function validRevision(value: unknown): value is WorkRevision {
  return (
    typeof value === "string" &&
    /^[1-9][0-9]{0,19}$/u.test(value) &&
    BigInt(value) <= 9_223_372_036_854_775_807n
  );
}

/** Correlation only. Rust mints every durable entity and all execution authority. */
export function commandId(): WorkCommandId {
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
