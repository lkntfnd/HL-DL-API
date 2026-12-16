<script lang="ts">
  import {
    BaselineSeries,
    ColorType,
    createChart,
    CrosshairMode,
    LineSeries,
    LineStyle,
    type IChartApi,
    type ISeriesApi,
    type MouseEventParams,
    type SeriesType,
    type UTCTimestamp,
  } from 'lightweight-charts';
  import { onMount, untrack } from 'svelte';
  import { theme } from '../../theme/theme.svelte';
  import { utcDateTime } from '../../format';
  import { TickClearance } from '../_market/tick-clearance';
  import { summarize, toSeries, type ChartPane } from './chart';

  let { panes, label }: { panes: readonly ChartPane[]; label: string } = $props();

  let host = $state<HTMLDivElement>();
  let chart: IChartApi | null = null;
  let series: ISeriesApi<SeriesType>[] = [];
  let shape = '';
  let hover = $state<{ time: number; values: (number | null)[] } | null>(null);

  function token(name: string): string {
    return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  }

  function build(current: readonly ChartPane[]) {
    if (!chart) return;
    for (const s of series) chart.removeSeries(s);
    series = current.map((pane, index) => {
      const clearance = new TickClearance(token('--panel'));
      const priceFormat = {
        type: 'custom' as const,
        formatter: pane.format,
        tickmarksFormatter: clearance.tickmarks(pane.format),
        minMove: 1e-9,
      };
      const common = { priceFormat, priceLineVisible: false, lineWidth: 2 as const };
      const added: ISeriesApi<SeriesType> =
        pane.kind === 'baseline'
          ? chart!.addSeries(
              BaselineSeries,
              {
                ...common,
                baseValue: { type: 'price', price: 0 },
                topLineColor: token('--up'),
                topFillColor1: token('--up-wash'),
                topFillColor2: token('--up-wash'),
                bottomLineColor: token('--down'),
                bottomFillColor1: token('--down-wash'),
                bottomFillColor2: token('--down-wash'),
              },
              index,
            )
          : chart!.addSeries(
              LineSeries,
              { ...common, color: index === 0 ? token('--amber') : token('--text-2') },
              index,
            );
      added.attachPrimitive(clearance);
      return added;
    });
    chart.panes().forEach((pane, i) => pane.setStretchFactor(current[i]?.weight ?? 1));
  }

  function options() {
    const rule = token('--rule');
    return {
      autoSize: true,
      layout: {
        background: { type: ColorType.Solid, color: token('--panel') },
        textColor: token('--text-3'),
        fontFamily: token('--font-mono'),
        fontSize: 11,
        attributionLogo: false,
        panes: { separatorColor: rule, separatorHoverColor: rule, enableResize: false },
      },
      grid: {
        vertLines: { visible: false },
        horzLines: { color: token('--panel-raised') },
      },
      rightPriceScale: { borderColor: rule },
      timeScale: { borderColor: rule, timeVisible: true, secondsVisible: false },
      crosshair: {
        mode: CrosshairMode.Magnet,
        vertLine: {
          color: token('--amber-dim'),
          style: LineStyle.Solid,
          labelBackgroundColor: token('--amber-wash'),
        },
        horzLine: {
          color: token('--amber-dim'),
          style: LineStyle.Dotted,
          labelBackgroundColor: token('--amber-wash'),
        },
      },
      handleScale: { axisPressedMouseMove: false },
    };
  }

  onMount(() => {
    if (!host) return;
    chart = createChart(host, options());
    const onMove = (param: MouseEventParams) => {
      if (param.time === undefined) {
        hover = null;
        return;
      }
      hover = {
        time: (param.time as UTCTimestamp) * 1000,
        values: series.map((s) => {
          const d = param.seriesData.get(s);
          return d && 'value' in d ? d.value : null;
        }),
      };
    };
    chart.subscribeCrosshairMove(onMove);
    return () => {
      chart?.unsubscribeCrosshairMove(onMove);
      chart?.remove();
      chart = null;
      series = [];
      shape = '';
    };
  });

  $effect(() => {
    const current = panes;
    const data = current.map((p) => toSeries(p.points));
    if (!chart) return;
    const nextShape = current.map((p) => `${p.id}:${p.kind}`).join('|');
    const rebuilt = nextShape !== shape;
    if (rebuilt) {
      build(current);
      shape = nextShape;
    }
    data.forEach((d, i) => series[i]?.setData(d));
    if (rebuilt) chart.timeScale().fitContent();
  });

  $effect(() => {
    if (theme.revision === 0) return;
    untrack(() => {
      if (!chart) return;
      chart.applyOptions(options());
      build(panes);
      panes.forEach((p, i) => series[i]?.setData(toSeries(p.points)));
    });
  });

  const latest = $derived(
    panes.map((p) => {
      const last = p.points[p.points.length - 1];
      return last ? last.value : null;
    }),
  );
  const shownTime = $derived(hover?.time ?? panes[0]?.points[panes[0].points.length - 1]?.time);
  const shown = $derived(hover?.values ?? latest);

  const summary = $derived(
    panes
      .map((p) => {
        const s = summarize(p.points);
        if (!s) return `${p.name}: no data.`;
        return `${p.name} from ${utcDateTime(s.from)} to ${utcDateTime(s.to)} UTC: low ${p.format(s.min)}, high ${p.format(s.max)}, first ${p.format(s.first)}, last ${p.format(s.last)}, change ${p.format(s.last - s.first)}.`;
      })
      .join(' '),
  );
</script>

<figure class="chart">
  <figcaption>
    <span class="time">{utcDateTime(shownTime)} UTC</span>
    {#each panes as pane, i (pane.id)}
      {@const v = shown[i] ?? null}
      <span class="item">
        <span class="name">{pane.name}</span>
        <span class="value">{v === null ? '--' : pane.format(v)}</span>
      </span>
    {/each}
    <span class="visually-hidden">{label} {summary}</span>
  </figcaption>
  <div class="plot" bind:this={host} aria-hidden="true"></div>
</figure>

<style>
  .chart {
    display: flex;
    flex-direction: column;
    margin: 0;
    min-height: 0;
    height: 100%;
  }
  figcaption {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-5);
    padding: var(--space-2) var(--space-4);
    font-size: var(--fs-2);
    color: var(--text-3);
  }
  .item {
    display: inline-flex;
    gap: var(--space-3);
  }
  .value {
    color: var(--text);
  }
  .plot {
    position: relative;
    flex: 1 1 auto;
    min-height: 0;
  }
</style>
