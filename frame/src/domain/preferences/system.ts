import { aiEnabled, enabled, value } from "./preferences.svelte";

/** Desks, Inbox and pages grouped by desk. Stage 3 stores this switch; callers stay. */
export const systemOn = () => value("home.mode") === "home";
export const agentsOn = () => systemOn() && aiEnabled() && enabled("work");
