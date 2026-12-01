const MAC_HOME = /^\/Users\/[^/]+(?=\/|$)/u;
const WINDOWS_HOME = /^(?:\\\\\?\\)?[a-z]:\\Users\\[^\\]+(?=\\|$)/iu;

export function folderLabel(path: string) {
  const label = path.replace(MAC_HOME, "~").replace(WINDOWS_HOME, "~");
  const characters = Array.from(label);
  const middle = Math.ceil(characters.length / 2);
  return { head: characters.slice(0, middle).join(""), tail: characters.slice(middle).join("") };
}
