import { fromSnapshot, type HomeModel, type Refusal } from "$domain/home";
import { ended, failedAt, first, opened, snapshot, wireSearch } from "$shared/testing/home-wire";
import {
  HOME_TABS,
  NOW,
  arriving,
  bare,
  busyWire,
  compare,
  failed,
  figma,
  figmaLocal,
  grinders,
  large,
  long,
  raycast,
  rtl,
  studio,
  todayWire,
  type Wire,
} from "$shared/testing/home-scenes";

export * from "$shared/testing/home-scenes";

type Held = {
  unfolded?: ReadonlySet<string>;
  waiting?: ReadonlySet<string>;
  refused?: ReadonlyMap<string, Refusal>;
};

/** Home's model from native searches, newest first, as the domain derives it. */
export const home = (searches: Wire[], held: Held = {}): HomeModel =>
  fromSnapshot(snapshot(searches), { tabs: HOME_TABS, ...held }, NOW);

/** A full Home: a day of twenty-two searches and two days before it, thirty-two in all. */
export const busy = (): HomeModel => home(busyWire());

export const today = (): HomeModel => home(todayWire());

export const states = (): HomeModel => home([arriving(), figma(), failed()], figmaLocal);

export const edges = (): HomeModel => home([long(), rtl()]);

export const rtlFirst = (): HomeModel => home([rtl(), long()]);

export const thinPlaces = (): HomeModel => home([studio(), bare(), raycast()]);

export const comparing = (): HomeModel => home([compare(0), raycast()]);

/** Stripe's large site with its documentation unfolded, as the person left it. */
export const largeOpen = (): HomeModel =>
  home([large()], { unfolded: new Set(["q-stripe/documentation"]) });

/** Stripe with pages opened from its site, a section, a result and pages of its documentation. */
const openedWire = (): Wire => ({
  ...large(),
  pages: [
    opened("pricing", "Pricing & fees | Stripe", "stripe.com", "tab-pricing"),
    opened("site", "Stripe | Financial infrastructure", "stripe.com"),
    opened("also-1", "Is Stripe worth it for a small shop?", "reddit.com"),
    opened("docs8", "API keys | Stripe Documentation", "docs.stripe.com"),
    opened("docs6", "Webhooks | Stripe Documentation", "docs.stripe.com"),
  ],
});

export const openedPages = (): HomeModel =>
  home([openedWire()], { unfolded: new Set(["q-stripe/documentation"]) });

/** Each way a search can go quiet: a site that refused, a side with no site, results that could not be read. */
export const quietFailures = (): HomeModel =>
  home([
    failed(),
    wireSearch({
      id: "q-browsers",
      text: "chrome vs safari",
      at: NOW - 30 * 60_000,
      kind: "compare",
      changes: [
        first(1, null, [
          {
            title: "Chrome vs Safari: which browser is faster on a Mac?",
            host: "macworld.com",
            kind: "page",
          },
          { title: "Safari or Chrome for battery life", host: "reddit.com", kind: "discussion" },
          { title: "Browser speed test, 2026", host: "youtube.com", kind: "video" },
        ]),
        failedAt(2, "missing", 0),
        failedAt(3, "unavailable", 1),
        ended(4),
      ],
    }),
    wireSearch({
      id: "q-blocked",
      text: "cheap flights porto",
      at: NOW - 50 * 60_000,
      changes: [ended(1, "challenge")],
    }),
  ]);

/** A full desk: several searches at their link limits, as a working afternoon leaves it. */
export const fullDesk = (): HomeModel =>
  home(
    [
      openedWire(),
      compare(0),
      raycast(),
      figma(),
      grinders(),
      { ...large(), id: "q-stripe-2", text: "stripe connect", at_ms: NOW - 6 * 3_600_000 },
      { ...arriving(7), id: "q-vercel-2" },
    ],
    { ...figmaLocal, unfolded: new Set([...figmaLocal.unfolded, "q-stripe/documentation"]) },
  );
