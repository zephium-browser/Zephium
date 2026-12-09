import type { RuntimeSecurityAdvisory } from "$shared/ipc/bindings";

const CHANGELOG = "https://zephium.app/changelog#v";
const SEMVER = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/u;

/** The site's changelog entry for a version: its anchor is the version with
 *  dots as hyphens (1.0.0-beta.2 is v1-0-0-beta-2), and build metadata, which
 *  is not part of a release's name, left off. */
export const releaseNotesUrl = (version: string) =>
  `${CHANGELOG}${(version.split("+")[0] ?? "").replace(/[^0-9A-Za-z]+/gu, "-")}`;

/** Compare decimal identifiers exactly, including those too large for Number. */
function compareNumeric(a: string, b: string): number {
  const left = a.replace(/^0+(?=\d)/u, "");
  const right = b.replace(/^0+(?=\d)/u, "");
  if (left.length !== right.length) return left.length < right.length ? -1 : 1;
  if (left === right) return 0;
  return left < right ? -1 : 1;
}

function comparePrerelease(a: string | undefined, b: string | undefined): number {
  if (a === b) return 0;
  // A release outranks every prerelease of the same version.
  if (a === undefined) return 1;
  if (b === undefined) return -1;
  const left = a.split(".");
  const right = b.split(".");
  for (let index = 0; index < Math.max(left.length, right.length); index += 1) {
    const x = left[index];
    const y = right[index];
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    const xNumeric = /^\d+$/u.test(x);
    const yNumeric = /^\d+$/u.test(y);
    if (xNumeric && yNumeric) {
      const order = compareNumeric(x, y);
      if (order !== 0) return order;
    } else if (xNumeric !== yNumeric) {
      return xNumeric ? -1 : 1;
    } else if (x !== y) {
      return x < y ? -1 : 1;
    }
  }
  return 0;
}

/** Semantic-version order; null when either side is not a version. */
export function compareVersions(a: string, b: string): number | null {
  const left = SEMVER.exec(a);
  const right = SEMVER.exec(b);
  if (!left || !right) return null;
  for (let part = 1; part <= 3; part += 1) {
    const order = compareNumeric(left[part]!, right[part]!);
    if (order !== 0) return order;
  }
  return comparePrerelease(left[4], right[4]);
}

export type SystemUpdateTarget = "operating_system" | "browser_runtime";

/** The platform update the runtime recommends, if any. Review notices stay
 *  internal: they ask nothing a person can act on. */
export function systemUpdateTarget(
  advisories: readonly RuntimeSecurityAdvisory[],
): SystemUpdateTarget | null {
  for (const advisory of advisories.slice(0, 6)) {
    if (advisory.kind !== "update_recommended") continue;
    if (advisory.update_target === "operating_system") return "operating_system";
    if (advisory.update_target === "browser_runtime") return "browser_runtime";
  }
  return null;
}
