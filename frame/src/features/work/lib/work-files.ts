/** Display helpers for granted folders and the files a run touched. */
const SEPARATOR = /[/\\]/u;
/** Windows' verbatim prefix, which canonical paths and long-path APIs carry. */
const VERBATIM = /^\\\\\?\\/u;
const HOME = /^(?:\/Users\/[^/]+|\/home\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)(?=[/\\]|$)/u;

/** The last segment of a path: what a person calls the file or the folder. */
export function fileName(path: string): string {
  return path.split(SEPARATOR).filter(Boolean).at(-1) ?? path;
}

/** The folder a file sits in, as a person reads it. */
export function fileFolder(path: string): string {
  const parts = path.split(SEPARATOR);
  parts.pop();
  // A verbatim path keeps its own separators when joined back, so its prefix
  // still reads as one and homePath can look past it.
  return homePath(parts.join(VERBATIM.test(path) ? "\\" : "/"));
}

/** The path as a person reads it: their home folder is `~`. */
export function homePath(path: string): string {
  // A canonical Windows path keeps the verbatim prefix; read past it to find home.
  const plain = path.replace(VERBATIM, "");
  const short = plain.replace(HOME, "~");
  return short === plain ? path : short;
}
