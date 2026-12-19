/** The page host without its port, or an empty string on incomplete input.
 * WebKit before Safari 18 lacks URL.parse(). */
export function hostnameOf(address: string): string {
  if (!address) return "";
  try {
    return new URL(address).hostname;
  } catch {
    return "";
  }
}
