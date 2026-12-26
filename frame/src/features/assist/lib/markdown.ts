import { Marked, type Token, type TokenizerExtension, type Tokens } from "marked";

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "strong" | "em" | "del"; children: Inline[] }
  | { kind: "code"; text: string }
  | { kind: "link"; href: string; children: Inline[] }
  /** `after` is the punctuation that follows it, kept on its line. */
  | { kind: "cite"; n: number; after: string }
  | { kind: "break" }
  /** Words that arrived a moment ago; they ink in as they land. */
  | { kind: "fresh"; text: string; key: number };

export type Block =
  | { kind: "paragraph"; children: Inline[] }
  | { kind: "heading"; children: Inline[] }
  | { kind: "list"; ordered: boolean; start: number; items: Block[][] }
  | { kind: "code"; text: string }
  | { kind: "quote"; children: Block[] }
  | { kind: "rule" };

/** A cite mark, `⟦n⟧`, as Rust writes it into the text. */
const cite: TokenizerExtension = {
  name: "cite",
  level: "inline",
  start: (source) => {
    const at = source.indexOf("⟦");
    return at === -1 ? undefined : at;
  },
  tokenizer(source) {
    const match = /^⟦(\d{1,3})⟧/u.exec(source);
    return match ? { type: "cite", raw: match[0], n: Number(match[1]) } : undefined;
  },
};

const lexer = new Marked({ gfm: true, breaks: false, extensions: [cite] });

const safeHref = (href: string) => /^https?:\/\//iu.test(href.trim());

function inline(tokens: readonly Token[] | undefined): Inline[] {
  const out: Inline[] = [];
  for (const token of tokens ?? []) {
    switch (token.type) {
      case "strong":
      case "em":
      case "del":
        out.push({ kind: token.type, children: inline((token as Tokens.Strong).tokens) });
        break;
      case "codespan":
        out.push({ kind: "code", text: (token as Tokens.Codespan).text });
        break;
      case "link": {
        const link = token as Tokens.Link;
        const children = inline(link.tokens);
        if (safeHref(link.href)) out.push({ kind: "link", href: link.href.trim(), children });
        else out.push(...children);
        break;
      }
      case "cite":
        out.push({ kind: "cite", n: (token as unknown as { n: number }).n, after: "" });
        break;
      case "br":
        out.push({ kind: "break" });
        break;
      case "text": {
        const text = token as Tokens.Text;
        if (text.tokens?.length) out.push(...inline(text.tokens));
        else out.push({ kind: "text", text: text.text });
        break;
      }
      case "escape":
        out.push({ kind: "text", text: (token as Tokens.Escape).text });
        break;
      case "image":
        out.push({ kind: "text", text: (token as Tokens.Image).text });
        break;
      default:
        // Raw HTML and anything else is shown as the words it is, never markup.
        out.push({ kind: "text", text: token.raw });
    }
  }
  return glue(out);
}

/** A cite never starts a line with the comma after it. */
function glue(nodes: Inline[]): Inline[] {
  nodes.forEach((node, at) => {
    const next = nodes[at + 1];
    if (node.kind !== "cite" || next?.kind !== "text") return;
    const lead = /^[,.;:!?)\]”’]+/u.exec(next.text)?.[0];
    if (!lead) return;
    node.after = lead;
    next.text = next.text.slice(lead.length);
  });
  return nodes.filter((node) => node.kind !== "text" || node.text !== "");
}

/** A table's rows as lines of their cells: the words keep their marks, the
 *  pipes and the delimiter row do not. */
function tableLines(table: Tokens.Table): Block[] {
  const lines: Block[] = [];
  for (const cells of [table.header, ...table.rows]) {
    const children = cells
      .map((cell) => inline(cell.tokens))
      .flatMap((cell, at): Inline[] => (at ? [{ kind: "text", text: " · " }, ...cell] : cell));
    if (children.length) lines.push({ kind: "paragraph", children });
  }
  return lines;
}

/** A task item's box rides the line of its words, as a loose list already writes it. */
function task(tokens: readonly Token[], parts: Block[]): Block[] {
  const box = tokens.find((token): token is Tokens.Checkbox => token.type === "checkbox");
  if (!box) return parts;
  const mark = box.checked ? "[x] " : "[ ] ";
  const first = parts[0];
  if (first?.kind === "paragraph") first.children.unshift({ kind: "text", text: mark });
  else parts.unshift({ kind: "paragraph", children: [{ kind: "text", text: mark.trimEnd() }] });
  return parts;
}

function blocks(tokens: readonly Token[]): Block[] {
  const out: Block[] = [];
  for (const token of tokens) {
    switch (token.type) {
      case "space":
        break;
      // A link definition names a link; it is not words to show.
      case "def":
        break;
      case "paragraph":
        out.push({ kind: "paragraph", children: inline((token as Tokens.Paragraph).tokens) });
        break;
      case "text": {
        const text = token as Tokens.Text;
        out.push({
          kind: "paragraph",
          children: text.tokens ? inline(text.tokens) : [{ kind: "text", text: text.text }],
        });
        break;
      }
      case "heading":
        out.push({ kind: "heading", children: inline((token as Tokens.Heading).tokens) });
        break;
      case "list": {
        const list = token as Tokens.List;
        out.push({
          kind: "list",
          ordered: list.ordered,
          start: typeof list.start === "number" ? list.start : 1,
          items: list.items.map((item) =>
            task(item.tokens, blocks(item.tokens.filter((token) => token.type !== "checkbox"))),
          ),
        });
        break;
      }
      case "code":
        out.push({ kind: "code", text: (token as Tokens.Code).text });
        break;
      case "table":
        out.push(...tableLines(token as Tokens.Table));
        break;
      case "blockquote":
        out.push({ kind: "quote", children: blocks((token as Tokens.Blockquote).tokens) });
        break;
      case "hr":
        out.push({ kind: "rule" });
        break;
      default:
        if (token.raw.trim())
          out.push({ kind: "paragraph", children: [{ kind: "text", text: token.raw.trim() }] });
    }
  }
  return out;
}

/** A delta's offset and length in the original text, newest last. */
export type Arrival = { at: number; length: number };

type StreamCache = {
  prefix: string;
  blocks: readonly Block[];
};

let streamCache: StreamCache | null = null;

function isClosedBoundaryToken(token: Token): boolean {
  switch (token.type) {
    case "paragraph":
    case "heading":
    case "hr":
      return true;
    case "code":
      return (token as Tokens.Code).codeBlockStyle !== "indented";
    default:
      return false;
  }
}

function hasBlankLine(raw: string): boolean {
  return /\n[ \t]*\n/u.test(raw);
}

/**
 * Finds the longest leading token slice that cannot be altered by later
 * streaming text (barring a reference link definition, which triggers a full
 * reparse). Returns the exclusive token index and its byte/char length.
 */
function stableSplit(tokens: readonly Token[]): { index: number; length: number } {
  let offset = 0;
  let splitIndex = 0;
  let splitLength = 0;
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i]!;
    if (token.type === "def") return { index: 0, length: 0 };
    offset += token.raw.length;
    if (
      i + 2 < tokens.length &&
      isClosedBoundaryToken(token) &&
      tokens[i + 1]!.type === "space" &&
      hasBlankLine(tokens[i + 1]!.raw)
    ) {
      const next = tokens[i + 1]!;
      splitIndex = i + 2;
      splitLength = offset + next.raw.length;
    }
  }
  return { index: splitIndex, length: splitLength };
}

function applyFresh(tokens: readonly Token[], tree: Block[], arrivals: readonly Arrival[]) {
  if (!arrivals.length) return;
  // The last visible text precedes trailing definitions and their blank lines.
  let hidden = 0;
  let definition = false;
  for (let i = tokens.length - 1; i >= 0; i--) {
    const token = tokens[i]!;
    if (token.type !== "space" && token.type !== "def") break;
    definition ||= token.type === "def";
    hidden += token.raw.length;
  }
  if (definition) {
    const visible: Arrival[] = [];
    for (let i = arrivals.length - 1; i >= 0; i--) {
      const arrival = arrivals[i]!;
      if (arrival.length > hidden)
        visible.unshift({ at: arrival.at, length: arrival.length - hidden });
      hidden = Math.max(0, hidden - arrival.length);
    }
    markFresh(tree, visible);
  } else markFresh(tree, arrivals);
}

/**
 * The reply's markdown as blocks to render. Nothing here becomes HTML: every
 * word reaches the page as text. `arrivals` are the latest deltas of a text
 * still streaming; the words they brought are split off the end so they can
 * ink in.
 */
export function parse(source: string, arrivals: readonly Arrival[] = []): Block[] {
  if (source.includes("\r")) {
    // Keep the original offset as the animation key. A CR already counted
    // as a newline when its LF arrives in a later delta.
    arrivals = arrivals.flatMap(({ at, length }) => {
      const split = source[at - 1] === "\r" && source[at] === "\n";
      const delta = source.slice(split ? at + 1 : at, at + length);
      return delta ? [{ at, length: delta.replaceAll("\r\n", "\n").length }] : [];
    });
    source = source.replace(/\r\n?/gu, "\n");
  }
  // Even a nested or unfinished reference definition can change earlier blocks
  // when its title or destination arrives. It need not be a top-level def token.
  const mayDefineLink = source.includes("]:");
  if (
    !mayDefineLink &&
    streamCache !== null &&
    source.length > streamCache.prefix.length &&
    source.startsWith(streamCache.prefix)
  ) {
    const tail = source.slice(streamCache.prefix.length);
    const tailTokens = lexer.lexer(tail);
    if (Object.keys(tailTokens.links).length === 0) {
      const split = stableSplit(tailTokens);
      if (split.index > 0) {
        const stable = [...streamCache.blocks, ...blocks(tailTokens.slice(0, split.index))];
        const restTokens = tailTokens.slice(split.index);
        const rest = blocks(restTokens);
        if (rest.length > 0) {
          streamCache = {
            prefix: source.slice(0, streamCache.prefix.length + split.length),
            blocks: stable,
          };
          applyFresh(restTokens, rest, arrivals);
          return [...stable, ...rest];
        }
      } else {
        const tailBlocks = blocks(tailTokens);
        if (tailBlocks.length > 0) {
          applyFresh(tailTokens, tailBlocks, arrivals);
          return [...streamCache.blocks, ...tailBlocks];
        }
      }
    }
  }

  const tokens = lexer.lexer(source);
  const split = mayDefineLink || Object.keys(tokens.links).length ? null : stableSplit(tokens);
  if (split && split.index > 0) {
    const stable = blocks(tokens.slice(0, split.index));
    const restTokens = tokens.slice(split.index);
    const rest = blocks(restTokens);
    if (rest.length > 0) {
      streamCache = { prefix: source.slice(0, split.length), blocks: stable };
      applyFresh(restTokens, rest, arrivals);
      return [...stable, ...rest];
    }
  }

  streamCache = null;
  const tree = blocks(tokens);
  applyFresh(tokens, tree, arrivals);
  return tree;
}

function lastInlines(tree: Block[]): Inline[] | null {
  const block = tree.at(-1);
  if (!block) return null;
  switch (block.kind) {
    case "paragraph":
    case "heading":
      return block.children;
    case "list":
      return lastInlines(block.items.at(-1) ?? []);
    case "quote":
      return lastInlines(block.children);
    default:
      return null;
  }
}

function markFresh(tree: Block[], arrivals: readonly Arrival[]) {
  let inlines = lastInlines(tree);
  while (inlines) {
    const last = inlines.at(-1);
    if (last?.kind === "text") break;
    inlines = last && "children" in last ? last.children : null;
  }
  const leaf = inlines?.at(-1);
  if (!inlines || leaf?.kind !== "text") return;
  let rest = leaf.text;
  const fresh: Inline[] = [];
  for (let index = arrivals.length - 1; index >= 0 && rest; index--) {
    const arrival = arrivals[index]!;
    const length = Math.min(arrival.length, rest.length);
    fresh.unshift({ kind: "fresh", text: rest.slice(rest.length - length), key: arrival.at });
    rest = rest.slice(0, rest.length - length);
  }
  inlines.splice(
    inlines.length - 1,
    1,
    ...(rest ? [{ kind: "text", text: rest } as const] : []),
    ...fresh,
  );
}
