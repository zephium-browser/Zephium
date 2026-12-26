export function hostnameOf(address: string): string {
  if (!address) return "";
  try {
    return new URL(address).hostname;
  } catch {
    return "";
  }
}
