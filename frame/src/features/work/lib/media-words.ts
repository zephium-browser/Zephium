import type { MediaOrigin } from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";
import { host } from "./project-environment-stage";

/** Where a picture or file came from, in the person's words: the site, or their computer. */
export function mediaOrigin(origin: MediaOrigin): string {
  if (origin.kind === "imported") return m.work_media_from_computer();
  const site = host(origin.url).replace(/^www\./u, "");
  return site ? m.work_media_from_site({ site }) : "";
}
