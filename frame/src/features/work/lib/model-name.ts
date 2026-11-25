/** "gpt-5.6-luna" as a person reads it: "GPT-5.6 Luna". */
export function modelName(id: string): string {
  const [family = "", version, ...rest] = id.split("-");
  const head = /^gpt$/iu.test(family) ? "GPT" : family.charAt(0).toUpperCase() + family.slice(1);
  const words = rest.map((word) => word.charAt(0).toUpperCase() + word.slice(1));
  return [version ? `${head}-${version}` : head, ...words].join(" ");
}
