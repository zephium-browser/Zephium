import { getContext } from "svelte";
import type { Attachment } from "svelte/attachments";
import { focusStop } from "$shared/canvas";
import { homeTop, type HomeTop } from "./context";

/**
 * A node's stop on the desk: the keyboard roves to it, a click selects it
 * (with Shift, Command or Control, adds it), a double click opens it, and
 * the pointer resting on it shows what it is. Call it while a node starts.
 */
export function nodeStop(): (id: string) => Attachment<HTMLElement> {
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  return (id) => (element) => {
    const release = at(id)(element);
    const click = (event: MouseEvent) => {
      if (event.detail > 1) return;
      top.select(id, event.shiftKey || event.metaKey || event.ctrlKey);
    };
    const open = () => top.activate(id);
    const enter = () => top.hover(id);
    const leave = () => top.hover(null);
    element.addEventListener("click", click);
    element.addEventListener("dblclick", open);
    element.addEventListener("pointerenter", enter);
    element.addEventListener("pointerleave", leave);
    return () => {
      if (typeof release === "function") release();
      element.removeEventListener("click", click);
      element.removeEventListener("dblclick", open);
      element.removeEventListener("pointerenter", enter);
      element.removeEventListener("pointerleave", leave);
    };
  };
}
