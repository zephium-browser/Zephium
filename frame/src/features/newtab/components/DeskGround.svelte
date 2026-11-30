<script lang="ts">
  import { onMount } from "svelte";
  import type { Rect, Viewport } from "$shared/canvas";
  import { DotCamera } from "../lib/dots";

  let { clear, camera }: { clear: readonly Rect[]; camera: Viewport | null } = $props();
  const id = $props.id();
  let svg: SVGSVGElement;
  let tile: SVGPatternElement;
  let grain: SVGCircleElement;
  let extra: SVGGElement;
  let move = $state<(view: Viewport | null) => void>();
  onMount(() => {
    const pan = svg.transform.baseVal.initialize(svg.createSVGTransform());
    const scale = tile.patternTransform.baseVal.initialize(svg.createSVGTransform());
    const radius = grain.r.baseVal;
    const grid = new DotCamera();
    move = (view) => {
      grid.update(view);
      if (grid.scaled) {
        scale.setScale(grid.tile.scale, grid.tile.scale);
        radius.value = grid.tile.radius;
        extra.style.opacity = grid.tile.opacity;
      }
      if (grid.moved) pan.setTranslate(grid.offset[0]!, grid.offset[1]!);
    };
  });
  const clearing = $derived(
    clear
      .map(
        ({ x, y, width, height }) =>
          `radial-gradient(ellipse ${width * 0.72 + 28}px ${height * 0.72 + 28}px at ${x + width / 2}px ${y + height / 2}px, transparent 70%, black 100%)`,
      )
      .join(", "),
  );
  $effect.pre(() => move?.(camera));
</script>

<div class="ground" aria-hidden="true" style:mask-image={clearing}>
  <div class="pools">
    <svg bind:this={svg}>
      <defs>
        <circle bind:this={grain} id={id + "-dot"} r="0.8" />
        <pattern
          bind:this={tile}
          {id}
          patternUnits="userSpaceOnUse"
          width="18"
          height="18"
          x="-2"
          y="-2"
        >
          <use href={"#" + id + "-dot"} x="2" y="2" />
          <g bind:this={extra} opacity="0">
            <use href={"#" + id + "-dot"} x="11" y="2" />
            <use href={"#" + id + "-dot"} x="2" y="11" />
            <use href={"#" + id + "-dot"} x="11" y="11" />
          </g>
        </pattern>
      </defs>
      <rect width="100%" height="100%" fill={"url(#" + id + ")"} />
    </svg>
  </div>
</div>

<style>
  .ground {
    position: absolute;
    inset: 0;
    pointer-events: none;
    mask-composite: intersect;
  }

  .pools {
    position: absolute;
    inset: 0;
    overflow: hidden;
    mask-image:
      radial-gradient(ellipse 32% 32% at 19% 25%, black, transparent),
      radial-gradient(ellipse 36% 36% at 85% 71%, black, transparent),
      radial-gradient(
        ellipse 22% 22% at 45% 89%,
        color-mix(in srgb, black 55%, transparent),
        transparent
      ),
      radial-gradient(
        ellipse 19% 19% at 75% 15%,
        color-mix(in srgb, black 50%, transparent),
        transparent
      );
  }

  svg {
    display: block;
    width: calc(100% + 36px);
    height: calc(100% + 36px);
    fill: var(--ground-dot);
  }

  @media (forced-colors: active) {
    .ground {
      display: none;
    }
  }
</style>
