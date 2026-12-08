import { unrepeated } from "./text";
import type { PickView } from "./types";

type Price = NonNullable<PickView["price"]>;

/** A currency a price already names: a symbol, a code, or a local word such as "zł". */
const NAMED = /[$€£¥₹₽₩₪₺₴]|(?:^|[\s\d])(?:[A-Z]{3}|zł|zl|kr|Kč|Ft|lei|R\$)(?=$|[\s\d.,/])/u;
const LEADING =
  /^\s*(\d{1,3}(?:[ ,.\u00a0\u202f]\d{3})*(?:[.,]\d{1,2})?(?!\d)|\d+(?:[.,]\d{1,2})?(?!\d))/u;

/** "1 234,56", "1,234.56", "359,00": the last separator before one or two digits is the decimal. */
function amountOf(text: string): number {
  const compact = text.replace(/[\s\u00a0\u202f]/gu, "");
  const decimal = /[.,](\d{1,2})$/u.exec(compact);
  const whole = (decimal ? compact.slice(0, decimal.index) : compact).replace(/[.,]/gu, "");
  return Number(decimal ? `${whole}.${decimal[1]}` : whole);
}

/** Whether a price as written names its currency. */
export const namesCurrency = (text: string) => NAMED.test(text);

/**
 * A price as people read it: as the page wrote it when that names its
 * currency, else its amount in the currency the record knows, its period kept
 * ("€89 / night"). A price with no currency anywhere stays as written.
 */
export function priceText(price: Price): string {
  const display = unrepeated(price.display.trim());
  if (!price.currency || namesCurrency(display)) return display;
  const lead = LEADING.exec(display);
  const amount = price.amount ?? (lead ? amountOf(lead[1]!) : NaN);
  if (!Number.isFinite(amount)) return display;
  let formatted: string;
  try {
    formatted = new Intl.NumberFormat(undefined, {
      style: "currency",
      currency: price.currency,
    }).format(amount);
  } catch {
    return display;
  }
  return lead ? `${formatted}${display.slice(lead[0].length)}` : formatted;
}
