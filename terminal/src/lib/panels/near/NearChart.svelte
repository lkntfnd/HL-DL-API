<script lang="ts">
  import { onMount } from 'svelte';
  import { utcTime } from '../../format';
  import { linePath, nearestIndex, niceCeil, type Series } from './history';

  interface Props {
    series: Series;
    from: number;
    to: number;
    description: string;
  }

  let { series, from, to, description }: Props = $props();

  const HEIGHT = 112;
  const PAD = { left: 40, right: 10, top: 18, bottom: 16 };

  let host = $state<HTMLDivElement>();
  let width = $state(0);
  let cursor = $state<number | null>(null);

  onMount(() => {
    if (!host) return;
    const observer = new ResizeObserver(([entry]) => {
      width = Math.floor(entry?.contentRect.width ?? 0);
    });
    observer.observe(host);
    return () => observer.disconnect();
  });

  const top = $derived(niceCeil(Math.max(1, ...series.points.map((p) => p.d))));
  const plotW = $derived(Math.max(0, width - PAD.left - PAD.right));
  const plotH = HEIGHT - PAD.top - PAD.bottom;
  const scale = $derived({
    x: (t: number) => PAD.left + ((t - from) / Math.max(1, to - from)) * plotW,
    y: (d: number) => PAD.top + plotH - (Math.min(d, top) / top) * plotH,
  });
  const yTicks = $derived([0, top / 2, top]);
  const xTicks = $derived([from, from + (to - from) / 2, to]);
  const paths = $derived(series.segments.map((s) => linePath(s, scale)));
  const focus = $derived(cursor === null ? series.last : (series.points[cursor] ?? null));

  const hhmm = (t: number) => utcTime(t).slice(0, 5);
  const pct = (d: number) => `${d.toFixed(2)} %`;

  function onPointer(e: PointerEvent) {
    const box = (e.currentTarget as SVGElement).getBoundingClientRect();
    const t = from + ((e.clientX - box.left - PAD.left) / Math.max(1, plotW)) * (to - from);
    const i = nearestIndex(series.points, t);
    cursor = i < 0 ? null : i;
  }

  function onKey(e: KeyboardEvent) {
    const n = series.points.length;
    if (n === 0) return;
    const at = cursor ?? n - 1;
    const moves: Record<string, number> = {
      ArrowLeft: at - 1,
      ArrowRight: at + 1,
      Home: 0,
      End: n - 1,
    };
    const next = moves[e.key];
    if (next === undefined) {
      if (e.key === 'Escape') cursor = null;
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    cursor = Math.min(Math.max(next, 0), n - 1);
  }
</script>

<div class="chart" bind:this={host}>
  <p class="readout" aria-live="polite">
    {#if focus}
      <strong>{pct(focus.d)}</strong>
      <span>{cursor === null ? 'latest' : 'at'} {utcTime(focus.t)} UTC</span>
      {#if series.closest}
        <span class="sep">closest {pct(series.closest.d)} at {hhmm(series.closest.t)}</span>
      {/if}
    {/if}
  </p>
  {#if width > 0}
    <svg
      {width}
      height={HEIGHT}
      role="slider"
      aria-label={description}
      aria-orientation="horizontal"
      aria-valuemin={0}
      aria-valuemax={Math.max(0, series.points.length - 1)}
      aria-valuenow={cursor ?? series.points.length - 1}
      aria-valuetext={focus ? `${pct(focus.d)} at ${utcTime(focus.t)} UTC` : 'no snapshots'}
      tabindex="0"
      onpointermove={onPointer}
      onpointerleave={() => (cursor = null)}
      onkeydown={onKey}
    >
      {#each yTicks as tick (tick)}
        <line
          class="grid"
          x1={PAD.left}
          x2={width - PAD.right}
          y1={scale.y(tick)}
          y2={scale.y(tick)}
        />
        <text class="axis" x={PAD.left - 6} y={scale.y(tick) + 3} text-anchor="end">
          {tick === 0 ? 'LIQ' : `${tick}%`}
        </text>
      {/each}
      {#each xTicks as tick, i (i)}
        <text
          class="axis"
          x={scale.x(tick)}
          y={HEIGHT - 3}
          text-anchor={i === 0 ? 'start' : i === 2 ? 'end' : 'middle'}
        >
          {hhmm(tick)}
        </text>
      {/each}
      {#each paths as d, i (i)}
        <path class="line" {d} />
      {/each}
      {#each series.segments as segment, i (i)}
        {#if segment.length === 1}
          <circle class="lone" cx={scale.x(segment[0]!.t)} cy={scale.y(segment[0]!.d)} r="2" />
        {/if}
      {/each}
      {#if focus}
        {#if cursor !== null}
          <line
            class="cross"
            x1={scale.x(focus.t)}
            x2={scale.x(focus.t)}
            y1={PAD.top}
            y2={PAD.top + plotH}
          />
        {/if}
        <circle class="marker" cx={scale.x(focus.t)} cy={scale.y(focus.d)} r="4" />
      {/if}
    </svg>
  {/if}
</div>

<style>
  .chart {
    position: relative;
    min-width: 0;
    overflow: hidden;
  }
  .readout {
    display: flex;
    gap: var(--space-4);
    height: var(--row-h);
    align-items: center;
    padding: 0 var(--space-4);
    color: var(--text-2);
    font-size: var(--fs-2);
    white-space: nowrap;
    overflow: hidden;
  }
  .readout strong {
    color: var(--text);
    font-weight: 700;
  }
  .sep {
    color: var(--text-3);
  }
  svg {
    display: block;
    cursor: crosshair;
  }
  .grid {
    stroke: var(--rule);
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
  .axis {
    fill: var(--text-3);
    font-size: var(--fs-1);
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
  .line {
    fill: none;
    stroke: var(--amber);
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .lone {
    fill: var(--amber);
  }
  .cross {
    stroke: var(--text-3);
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
  .marker {
    fill: var(--amber);
    stroke: var(--panel);
    stroke-width: 2;
  }
</style>
