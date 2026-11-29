import type { AreaConnections, RepoConnection } from "$shared/ipc/bindings";

/** Rust's bounds (`zephium_core::areas`). */
const MAX_AREA_REPOS = 16;
export const MAX_AREA_FOLDERS = 8;

export type RepoName = { owner: string; repo: string };
export type RepoProblem = "shape" | "duplicate" | "full";

/** A GitHub owner or repository name, as `zephium_core::github::valid_repo_part` accepts. */
export function validRepoPart(part: string): boolean {
  return part.length > 0 && part.length <= 100 && /^[A-Za-z0-9_][A-Za-z0-9._-]*$/u.test(part);
}

/**
 * A repository as a person writes it: `owner/name`, or its address on github.com
 * (with or without the scheme, a trailing `.git`, or a page inside it). Any other
 * host, a port or a sign-in in the address is not a repository.
 */
export function parseRepo(input: string): RepoName | null {
  let text = input.trim();
  if (!text || text.length > 512 || /\s/u.test(text)) return null;
  const address = /^(?:https:\/\/)?github\.com\/(.*)$/iu.exec(text);
  if (address) text = address[1]!;
  else if (/[:@]/u.test(text) || text.includes("//")) return null;
  const [owner = "", raw = ""] = text.split(/[/?#]/u);
  const repo = raw.replace(/\.git$/iu, "");
  return validRepoPart(owner) && validRepoPart(repo) ? { owner, repo } : null;
}

function sameRepo(a: RepoName, b: RepoName): boolean {
  return (
    a.owner.toLowerCase() === b.owner.toLowerCase() && a.repo.toLowerCase() === b.repo.toLowerCase()
  );
}

/** Why a repository cannot join these connections, or null when it can. */
export function repoProblem(
  name: RepoName | null,
  connections: AreaConnections,
): RepoProblem | null {
  if (!name) return "shape";
  if (connections.repos.some((one) => sameRepo(one, name))) return "duplicate";
  if (connections.repos.length >= MAX_AREA_REPOS) return "full";
  return null;
}

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** A new connection's id: a ULID, as Rust's `ResourceId` parses one. */
export function connectionId(
  now = Date.now(),
  random = crypto.getRandomValues(new Uint8Array(10)),
) {
  let time = "";
  for (let rest = Math.max(0, Math.floor(now)), at = 0; at < 10; at++) {
    time = CROCKFORD[rest % 32]! + time;
    rest = Math.floor(rest / 32);
  }
  let bits = 0;
  let value = 0;
  let tail = "";
  for (const byte of random) {
    value = (value << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      tail += CROCKFORD[(value >> bits) & 31]!;
    }
    value &= (1 << bits) - 1;
  }
  return time + tail;
}

export function addRepo(connections: AreaConnections, name: RepoName, id = connectionId()) {
  const repo: RepoConnection = { id, owner: name.owner, repo: name.repo };
  return { ...connections, repos: [...connections.repos, repo] };
}

export function withoutConnection(connections: AreaConnections, id: string): AreaConnections {
  return {
    repos: connections.repos.filter((one) => one.id !== id),
    folders: connections.folders.filter((one) => one.id !== id),
  };
}
