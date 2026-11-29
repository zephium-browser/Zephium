import { loadMaps } from "$domain/home";

/** The map domain and its host, fetched together so a map is drawn only once both are in. */
export const loadMapKit = () =>
  Promise.all([loadMaps(), import("./host.svelte")]).then(([domain, { MapHost }]) => ({
    domain,
    MapHost,
  }));
