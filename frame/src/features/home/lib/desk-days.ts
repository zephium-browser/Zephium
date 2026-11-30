import type { HomeModel } from "$domain/home";
import type { DeskDay } from "./layout";

/** The desk's days, newest first; today stays first even when it holds nothing yet. */
export function deskDays(model: HomeModel): DeskDay[] {
  return [model.today, ...model.earlier];
}
