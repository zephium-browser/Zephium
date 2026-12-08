import { pageFrameUrl, recordMediaUrl } from "$domain/resources";
import type { WorkExecutionFact, WorkPageV1 } from "$shared/ipc/bindings";
import { priceText } from "$features/objects";

/** A link the person pasted, as the listing it is: its picture, title, price and site. */
export type RequestLink = {
  url: string;
  host: string;
  title: string;
  price?: string;
  picture?: string;
};

const LINK = /https?:\/\/[^\s<>"'()]+[^\s<>"'().,;:!?]/giu;
/** At most this many listings under the words: a longer paste keeps its words. */
const MOST = 4;

const same = (a: string, b: string) => {
  try {
    const one = new URL(a);
    const two = new URL(b);
    return (
      one.host.replace(/^www\./u, "") === two.host.replace(/^www\./u, "") &&
      one.pathname.replace(/\/$/u, "") === two.pathname.replace(/\/$/u, "")
    );
  } catch {
    return false;
  }
};

/** "WD My Passport SSD - Allegro" reads as "WD My Passport SSD": the site stands beside it. */
function withoutSite(title: string, host: string): string {
  const brand = host
    .replace(/^www\./u, "")
    .split(".")[0]!
    .toLowerCase();
  const tail = /\s+[-|·–—]\s+([^-|·–—]{1,40})$/u.exec(title);
  return tail &&
    tail[1]!
      .toLowerCase()
      .replace(/[^a-z0-9]/gu, "")
      .includes(brand)
    ? title.slice(0, tail.index).trim()
    : title;
}

/** "/oferta/zewnetrzny-dysk-ssd-adata-sc610-500gb-12345" reads as "Zewnetrzny dysk ssd adata sc610 500gb". */
function slugTitle(url: URL): string {
  const segment = url.pathname
    .split("/")
    .filter(Boolean)
    .map((part) => decodeURIComponent(part).replace(/\.(html?|php|aspx?)$/iu, ""))
    .sort((a, b) => b.split(/[-_]/u).length - a.split(/[-_]/u).length)[0];
  if (!segment || !/[-_]/u.test(segment)) return url.hostname.replace(/^www\./u, "");
  const words = segment.split(/[-_+]+/u).filter((word) => word && !/^\d{5,}$/u.test(word));
  const text = words.join(" ");
  return text ? text[0]!.toLocaleUpperCase() + text.slice(1) : url.hostname;
}

/**
 * The person's words with their pasted links lifted out, and each link as the
 * listing the run read: the page's title and picture, a thing's price where
 * the run priced it. A link the run never opened still reads as its site and
 * the words of its address, never as a raw URL.
 */
export function requestLinks(
  request: string,
  runs: readonly WorkExecutionFact[],
  pages: readonly WorkPageV1[],
): { words: string; links: RequestLink[] } | null {
  const found = [...new Set(request.match(LINK) ?? [])].slice(0, MOST);
  if (!found.length) return null;
  const links = found.flatMap((url): RequestLink[] => {
    let parsed: URL;
    try {
      parsed = new URL(url);
    } catch {
      return [];
    }
    let title = "";
    let price: string | undefined;
    let picture: string | undefined;
    for (const run of runs) {
      for (const artifact of run.artifacts) {
        if (artifact.data.kind !== "picks") continue;
        const item = artifact.data.items.find((entry) => entry.url && same(entry.url, url));
        if (!item) continue;
        title ||= item.name;
        if (item.price)
          price ??= priceText({
            display: item.price.display,
            ...(item.price.currency ? { currency: item.price.currency } : {}),
          });
        if (item.record_media) picture ??= recordMediaUrl(item.record_media) ?? undefined;
      }
      for (const step of run.steps ?? []) {
        if (step.kind.kind !== "read" || !same(step.kind.url, url)) continue;
        title ||= step.local?.page_title?.trim() ?? "";
        const page = pages.find((entry) => entry.step === step.id && entry.frame);
        if (page?.frame)
          picture ??= pageFrameUrl(page.attempt, page.step, page.frame.generation) ?? undefined;
      }
    }
    return [
      {
        url,
        host: parsed.hostname.replace(/^www\./u, ""),
        title: title ? withoutSite(title, parsed.hostname) : slugTitle(parsed),
        ...(price ? { price } : {}),
        ...(picture ? { picture } : {}),
      },
    ];
  });
  const words = request
    .replace(LINK, " ")
    // An enumeration left with nothing after it ("1) 2)") goes with its links.
    .replace(/(?:^|\s)\(?\d{1,2}[).:]\s*(?=\s|$)/gu, " ")
    .replace(/\s+([?.!,])/gu, "$1")
    .replace(/\s+/gu, " ")
    .trim();
  return { words, links };
}
