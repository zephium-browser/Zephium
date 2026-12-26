import type { WorkArtifactDataV1, WorkCellValue, WorkCriterion } from "$shared/ipc/bindings";

const DECIMAL = /^[+-]?\d+(\.\d+)?$/u;
const YES = /^(yes|y|true|included|✓)$/iu;
const NO = /^(no|n|false|not included|none|✗)$/iu;

function localeNumber(text: string): string | null {
  const match = /^(\D*)(\d(?:.*\d)?)[^\d.,+\u2212-]*$/su.exec(text);
  if (!match) return null;
  const sign = match[1]!.replace(/[^.,+\u2212-]/gu, "").replace("\u2212", "-");
  const digits = match[2]!;
  let body = digits;
  if (/^\d{1,3}(?:[ \u00a0\u202f]\d{3})+(?:[.,]\d+)?$/u.test(digits)) {
    body = digits.replace(/[ \u00a0\u202f]/gu, "").replace(",", ".");
  } else if (/^\d{1,3}(?:,\d{3})+(?:\.\d+)?$/u.test(digits)) {
    body = digits.replaceAll(",", "");
  } else if (/^\d{1,3}(?:\.\d{3})+,\d+$/u.test(digits)) {
    body = digits.replaceAll(".", "").replace(",", ".");
  } else if (/^\d+,\d+$/u.test(digits)) {
    body = digits.replace(",", ".");
  }
  const number = `${sign}${body}`;
  return number.length <= 64 && DECIMAL.test(number) ? number : null;
}

/** A person's correction keeps the cell's kind when the text still fits it, and
 * otherwise says what they wrote: plain text is admissible under any criterion. */
function corrected(
  previous: WorkCellValue,
  criterion: WorkCriterion,
  grounded: boolean,
  raw: string,
): WorkCellValue {
  const text = raw.trim();
  if (!text) return { kind: "unknown" };
  if (criterion.kind.kind === "presence") {
    if (YES.test(text)) return { kind: "presence", present: true };
    if (NO.test(text)) return { kind: "presence", present: false };
    return { kind: "text", text };
  }
  const number = localeNumber(text);
  if (previous.kind === "money" && grounded && number !== null)
    return {
      kind: "money",
      amount: number,
      currency: previous.currency,
      ...(previous.observed_at ? { observed_at: previous.observed_at } : {}),
    };
  if (criterion.kind.kind === "measurement" && grounded && number !== null)
    return { kind: "measurement", value: number };
  if (criterion.kind.kind === "rating" && grounded && number !== null) {
    const value = Number(number);
    if (Number.isInteger(value) && value >= 0 && value <= criterion.kind.scale_max)
      return { kind: "rating", value };
  }
  return { kind: "text", text };
}

/** The same comparison with one cell corrected; anything out of range is refused. */
export function correctedMatrix(
  data: WorkArtifactDataV1,
  subject: number,
  criterion: number,
  text: string,
): WorkArtifactDataV1 | null {
  if (data.kind !== "comparison_matrix") return null;
  const row = data.cells[subject];
  const cell = row?.[criterion];
  const column = data.criteria[criterion];
  if (!row || !cell || !column) return null;
  const grounded = !!cell.evidence?.length || !!cell.general_knowledge;
  const value = corrected(cell.value, column, grounded, text);
  if (JSON.stringify(value) === JSON.stringify(cell.value)) return null;
  return {
    ...data,
    cells: data.cells.map((entries, index) =>
      index === subject
        ? entries.map((entry, position) => (position === criterion ? { ...entry, value } : entry))
        : entries,
    ),
  };
}
