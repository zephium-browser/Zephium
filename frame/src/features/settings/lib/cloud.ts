/** Zephium Cloud is shown before its service exists. This one flag stands for
 *  every figure the page draws that no server has sent; with it off, the page
 *  shows only what is true today. */
export const CLOUD_MOCK = true;

export type CloudMeter = { id: "runner" | "voice"; used: number; included: number };

export type CloudPreview = {
  /** The figures are examples: no server sent them. */
  example: boolean;
  plan: "free" | "pro";
  meters: CloudMeter[];
  runners: { id: string; name: string }[];
};

const EMPTY: CloudPreview = { example: false, plan: "free", meters: [], runners: [] };

/** What the page shows: invented figures while the flag is on, nothing otherwise. */
export function cloudPreview(mock = CLOUD_MOCK): CloudPreview {
  if (!mock) return EMPTY;
  return {
    example: true,
    plan: "free",
    meters: [
      { id: "runner", used: 3, included: 10 },
      { id: "voice", used: 18, included: 60 },
    ],
    runners: [],
  };
}
