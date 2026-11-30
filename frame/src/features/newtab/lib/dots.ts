import type { Viewport } from "$shared/canvas";

const PITCH = 18;
const alpha = Array.from({ length: 101 }, (_, index) => String(index / 100));

export class DotCamera {
  readonly offset = new Float64Array(2).fill(NaN);
  readonly tile = { scale: 1, radius: 0.8, opacity: "0" };
  moved = false;
  scaled = false;
  private zoom = NaN;

  update(view: Readonly<Viewport> | null) {
    this.moved = false;
    this.scaled = false;
    const z = view?.zoom ?? 1;
    const dx = view?.x ?? 0;
    const dy = view?.y ?? 0;
    if (!Number.isFinite(dx) || !Number.isFinite(dy) || !(z >= 0.2 && z <= 2)) return;
    if (this.zoom !== z) {
      this.zoom = z;
      this.scaled = true;
      let scale = z === 2 ? 1 : z;
      while (scale < 1) scale *= 2;
      this.tile.scale = scale;
      this.tile.radius = 0.8 / scale;
      const t = scale - 1;
      this.tile.opacity = alpha[Math.round(t * t * (3 - 2 * t) * 100)]!;
    }
    const pitch = PITCH * this.tile.scale;
    const offsetX = dx % pitch;
    const offsetY = dy % pitch;
    const x = offsetX > 0 ? offsetX - pitch : offsetX;
    const y = offsetY > 0 ? offsetY - pitch : offsetY;
    if (x !== this.offset[0] || y !== this.offset[1]) {
      this.moved = true;
      this.offset[0] = x;
      this.offset[1] = y;
    }
  }
}
