<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { direction, price } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import DivBar from '../_derivs/DivBar.svelte';
  import Grid from '../_derivs/Grid.svelte';
  import type { GridColumn } from '../_derivs/grid';
  import { barFraction } from '../_derivs/scale';
  import Seg from '../_derivs/Seg.svelte';
  import { nextSort } from '../_derivs/sort';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { MOVER_BY, MOVER_WINDOWS, type MoverSortKey, type MoversSettings } from './def';
  import {
    maxAbs,
    MEASURES,
    needsUptime,
    ranked,
    sortMovers,
    usesWindow,
    type RankedMover,
  } from './movers';

  let { panel, symbol, focused }: PanelProps<'MOVERS', MoversSettings> = $props();
  const settings = $derived(panel.settings);
  const measure = $derived(MEASURES[settings.by]);

  const movers = useResource(
    () => ({
      endpoint: '/api/movers.json',
      query: { by: settings.by, window: settings.window, limit: settings.limit },
    }),
    { everyMs: 20_000 },
  );

  const sort = $derived({ key: settings.sortKey, dir: settings.sortDir });
  const groups = $derived(
    movers.data
      ? [
          { name: measure.groups[0], rows: ranked(movers.data.gainers) },
          { name: measure.groups[1], rows: ranked(movers.data.losers) },
        ].map((g) => ({ ...g, rows: sortMovers(g.rows, sort.key, sort.dir) }))
      : [],
  );
  const max = $derived(movers.data ? maxAbs(movers.data.gainers, movers.data.losers) : 0);

  const body = $derived.by((): BodyState => {
    const state = resourceState(movers, {
      what: 'movers',
      isEmpty: (d) => d.gainers.length === 0 && d.losers.length === 0,
      empty: 'No coin has a value for this measure yet.',
    });
    if (state.kind !== 'empty' || !needsUptime(settings.by, settings.window)) return state;
    return {
      kind: 'warming',
      message: `Movers over ${settings.window} compare against the server's own per-minute samples, so they appear once the server has been up for ${settings.window}. The 24H window uses Hyperliquid's day figures and works right away.`,
    };
  });

  const columns = $derived<GridColumn[]>([
    { key: 'rank', label: '#', width: '5ch', numeric: true, sortable: true },
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    { key: 'value', label: measure.header, width: '11ch', numeric: true },
    { key: 'bar', label: '', width: '12ch' },
    { key: 'mark', label: 'MARK', width: '11ch', numeric: true, sortable: true },
  ]);

  function onsort(key: string) {
    const next = nextSort(sort, key as MoverSortKey, ['coin', 'rank']);
    workspaces.updateSettings(panel.id, { sortKey: next.key, sortDir: next.dir });
  }

  function save(patch: Partial<MoversSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={movers.lastUpdated}
  stale={movers.stale}
>
  {#snippet controls()}
    <Seg
      label="Rank by"
      value={settings.by}
      options={MOVER_BY.map((by) => ({ value: by, label: MEASURES[by].label }))}
      onchange={(by) => save({ by })}
      fit={2}
    />
    <Seg
      label="Window"
      value={settings.window}
      options={MOVER_WINDOWS.map((w) => ({
        value: w,
        label: w.toUpperCase(),
        disabled: !usesWindow(settings.by),
        title: usesWindow(settings.by) ? undefined : 'Funding is the current rate; no window',
      }))}
      onchange={(window) => save({ window })}
      fit={3}
    />
  {/snippet}
  {#snippet children()}
    <div class="wrap">
      <div class="groups">
        {#each groups as group (group.name)}
          <section aria-label={group.name}>
            <h3>{group.name}</h3>
            {#if group.rows.length === 0}
              <p class="none">None in this window.</p>
            {:else}
              <Grid
                caption="{group.name} by {measure.header}. Enter on a row sets the coin of this panel's link group."
                {columns}
                rows={group.rows}
                keyOf={(r: RankedMover) => r.coin}
                {sort}
                {onsort}
                current={symbol}
                stickyTop="var(--row-h)"
                onactivate={(r: RankedMover) => workspaces.setSymbol(r.coin, panel.id)}
              >
                {#snippet cell(row: RankedMover, column: GridColumn)}
                  {#if column.key === 'rank'}
                    <span class="muted">{row.rank}</span>
                  {:else if column.key === 'coin'}
                    {row.coin}
                  {:else if column.key === 'value'}
                    <span class={measure.signed ? direction(row.value) : ''}>
                      {measure.format(row.value)}
                    </span>
                  {:else if column.key === 'bar'}
                    <DivBar
                      fraction={(row.value < 0 ? -1 : 1) * barFraction(row.value, max)}
                      signed={measure.signed}
                    />
                  {:else}
                    {price(row.mark)}
                  {/if}
                {/snippet}
              </Grid>
            {/if}
          </section>
        {/each}
      </div>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .wrap {
    container-type: inline-size;
  }
  .groups {
    display: grid;
    align-content: start;
  }
  @container (min-width: 110ch) {
    .groups {
      grid-template-columns: 1fr 1fr;
      column-gap: var(--space-4);
    }
  }
  h3 {
    position: sticky;
    top: 0;
    z-index: 2;
    height: var(--row-h);
    padding: 0 var(--space-3);
    background: var(--panel);
    color: var(--amber);
    font-size: var(--fs-2);
    font-weight: 700;
    line-height: var(--row-h);
  }
  .none {
    padding: var(--space-3);
    color: var(--text-3);
  }
</style>
