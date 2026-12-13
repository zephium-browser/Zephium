<script lang="ts">
  import { onMount } from "svelte";
  import type { DividerView } from "$shared/ipc/bindings";
  import { layout } from "$domain/layout";

  const KEYBOARD_STEP = 12;
  const KEYBOARD_LARGE_STEP = 36;

  let animationFrame = 0;
  type Drag = { id: number; target: HTMLElement; cursor: string };
  let drag: Drag | null = null;
  let keyboard: { grabbing: boolean } | null = null;

  const coordinate = (value: number | null): number => value ?? 0;

  function center(divider: DividerView): { x: number; y: number } {
    return {
      x: coordinate(divider.x) + coordinate(divider.width) / 2,
      y: coordinate(divider.y) + coordinate(divider.height) / 2,
    };
  }

  function relativePosition(divider: DividerView): number {
    const point = center(divider);
    const total = divider.vertical ? window.innerWidth : window.innerHeight;
    const position = divider.vertical ? point.x : point.y;
    if (total <= 0) return 50;
    return Math.round(Math.min(100, Math.max(0, (position / total) * 100)));
  }

  function handleMove(event: PointerEvent): void {
    const current = drag;
    if (!current || event.pointerId !== current.id || animationFrame !== 0) return;

    const { clientX: x, clientY: y } = event;
    animationFrame = requestAnimationFrame(() => {
      if (drag !== current) return;
      animationFrame = 0;
      void layout.drag(x, y).catch(() => cancelDrag(current));
    });
  }

  function cancelDrag(current: Drag) {
    // A mouse can reuse its pointer ID before an earlier call rejects.
    if (drag === current) finishPointer(null, null);
  }

  function finishPointer(x: number | null, y: number | null): void {
    if (!drag) return;
    const { target, id, cursor } = drag;
    // Releasing capture can deliver lostpointercapture synchronously.
    drag = null;
    if (animationFrame !== 0) {
      cancelAnimationFrame(animationFrame);
      animationFrame = 0;
    }

    void layout.release(x, y);
    document.body.style.cursor = cursor;
    if (target.hasPointerCapture(id)) target.releasePointerCapture(id);
  }

  function handleUp(event: PointerEvent): void {
    if (event.pointerId !== drag?.id) return;

    // The final coordinate and release remain one ordered native command.
    // Separate fire-and-forget drag/release calls could persist the previous
    // animation frame's ratio.
    finishPointer(
      event.type === "pointerup" ? event.clientX : null,
      event.type === "pointerup" ? event.clientY : null,
    );
  }

  function handleBlur() {
    finishPointer(null, null);
    if (keyboard?.grabbing) {
      keyboard = null;
      void layout.release(null, null);
    }
  }

  function handleDown(event: PointerEvent, vertical: boolean): void {
    if (event.button !== 0) return;
    event.preventDefault();
    if (drag || keyboard) return;
    const target = event.currentTarget as HTMLElement;
    const id = event.pointerId;
    try {
      target.setPointerCapture(id);
      if (!target.hasPointerCapture(id)) return;
    } catch {
      // The pointer ended before this event reached the divider.
      return;
    }

    const current = { id, target, cursor: document.body.style.cursor };
    drag = current;
    document.body.style.cursor = vertical ? "col-resize" : "row-resize";
    void layout.grab(event.clientX, event.clientY).catch(() => cancelDrag(current));
  }

  async function handleKeydown(event: KeyboardEvent, divider: DividerView): Promise<void> {
    let direction = 0;
    if (divider.vertical && event.key === "ArrowLeft") direction = -1;
    if (divider.vertical && event.key === "ArrowRight") direction = 1;
    if (!divider.vertical && event.key === "ArrowUp") direction = -1;
    if (!divider.vertical && event.key === "ArrowDown") direction = 1;
    if (direction === 0) return;
    event.preventDefault();
    // Native has one captured divider, shared by pointer and keyboard input.
    if (drag || keyboard) return;
    const handle = event.currentTarget as HTMLElement;
    const step = event.shiftKey ? KEYBOARD_LARGE_STEP : KEYBOARD_STEP;
    const point = center(divider);
    const current = { grabbing: true };
    keyboard = current;

    try {
      await layout.grab(point.x, point.y);
      if (keyboard !== current) return;
      current.grabbing = false;
      if (!handle.isConnected) {
        await layout.release(null, null);
        return;
      }
      await layout.release(
        divider.vertical ? point.x + direction * step : point.x,
        divider.vertical ? point.y : point.y + direction * step,
      );
    } catch {
      // The window can close before the grab reaches native.
    } finally {
      if (keyboard === current) keyboard = null;
    }
  }

  onMount(() => {
    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", handleUp);
    window.addEventListener("pointercancel", handleUp);
    window.addEventListener("lostpointercapture", handleUp);
    window.addEventListener("blur", handleBlur);

    return () => {
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", handleUp);
      window.removeEventListener("pointercancel", handleUp);
      window.removeEventListener("lostpointercapture", handleUp);
      window.removeEventListener("blur", handleBlur);

      handleBlur();
    };
  });
</script>

<!-- The index is the only stable identity in the native projection. Keeping it
     as the key preserves each hit target while coordinates change, so browser
     pointer capture survives a drag frame. -->
{#each layout.dividers() as divider, index (index)}
  <div
    class="group fixed z-40 touch-none"
    style:left={`${coordinate(divider.x)}px`}
    style:top={`${coordinate(divider.y)}px`}
    style:width={`${coordinate(divider.width)}px`}
    style:height={`${coordinate(divider.height)}px`}
    style:cursor={divider.vertical ? "col-resize" : "row-resize"}
  >
    <input
      type="range"
      aria-label="Split position"
      aria-orientation={divider.vertical ? "vertical" : "horizontal"}
      min="0"
      max="100"
      value={relativePosition(divider)}
      class="peer absolute inset-0 m-0 h-full w-full touch-none appearance-none bg-transparent opacity-0 outline-none"
      style:cursor={divider.vertical ? "col-resize" : "row-resize"}
      onpointerdown={(event) => handleDown(event, divider.vertical)}
      onkeydown={(event) => void handleKeydown(event, divider)}
      oninput={(event) => (event.currentTarget.value = `${relativePosition(divider)}`)}
    />
    <span
      aria-hidden="true"
      class={`pointer-events-none absolute bg-border opacity-0 transition-opacity group-hover:opacity-80 peer-focus-visible:opacity-100 ${
        divider.vertical
          ? "top-0 bottom-0 left-1/2 w-px -translate-x-1/2"
          : "top-1/2 right-0 left-0 h-px -translate-y-1/2"
      }`}
    ></span>
  </div>
{/each}
