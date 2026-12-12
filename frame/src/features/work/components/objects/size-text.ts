/** A file's size as the system writes it: decimal units, one figure after the point below 10. */
export function size(bytes: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  const digits = () => (unit === 0 || value >= 10 ? 0 : 1);
  // The figure shown rounds, so a value just under a unit's edge belongs to
  // the next unit up: 999,950 bytes reads "1 MB", never "1,000 KB".
  while (unit < units.length - 1 && Number(value.toFixed(digits())) >= 1000) {
    value /= 1000;
    unit += 1;
  }
  const text = new Intl.NumberFormat(undefined, { maximumFractionDigits: digits() }).format(value);
  return `${text} ${units[unit]}`;
}
