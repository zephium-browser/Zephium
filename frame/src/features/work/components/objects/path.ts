import { IS_WINDOWS } from "$shared/platform";

/** A file's folder and its name, for a header that sets the name and quiets the rest. */
export function splitPath(path: string, windows = IS_WINDOWS) {
  const at = Math.max(path.lastIndexOf("/"), windows ? path.lastIndexOf("\\") : -1);
  return at < 0
    ? { folder: "", name: path }
    : { folder: path.slice(0, at + 1), name: path.slice(at + 1) };
}
