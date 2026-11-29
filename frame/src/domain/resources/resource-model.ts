export function newerRevision(candidate: string, current: string): boolean {
  const valid = (value: string) => /^[1-9][0-9]{0,18}$/u.test(value);
  return valid(candidate) && valid(current) && BigInt(candidate) > BigInt(current);
}
