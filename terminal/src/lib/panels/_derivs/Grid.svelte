<script lang="ts" generics="T">
  import { tick, type Snippet } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  import { rowTarget, type GridColumn } from './grid';
  import { ariaSort, type SortState } from './sort';

  interface Props {
    caption: string;
    columns: readonly GridColumn[];
    rows: readonly T[];
    keyOf: (row: T) => string;
    cell: Snippet<[T, GridColumn]>;
    sort?: SortState | null;
    onsort?: (key: string) => void;
    onactivate?: (row: T) => void;
    current?: string | null;
    stickyTop?: string;
  }

  let {
    caption,
    columns,
    rows,
    keyOf,
    cell,
    sort = null,
    onsort,
    onactivate,
    current = null,
    stickyTop = '0px',
  }: Props = $props();

  const minWidth = $derived(`calc(${columns.map((c) => c.width).join(' + ')})`);

  let activeKey = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      rows.findIndex((r) => keyOf(r) === (activeKey ?? current)),
    ),
  );
  let tbody = $state<HTMLTableSectionElement>();

  async function moveTo(index: number) {
    const row = rows[index];
    if (!row) return;
    activeKey = keyOf(row);
    await tick();
    tbody?.querySelector<HTMLElement>(`tr[data-key="${CSS.escape(activeKey)}"]`)?.focus();
  }

  function activate(row: T) {
    activeKey = keyOf(row);
    onactivate?.(row);
  }

  function onKey(e: KeyboardEvent, row: T, index: number) {
    if (e.altKey) return;
    const target = rowTarget(e.key, index, rows.length);
    if (target !== null) {
      e.preventDefault();
      void moveTo(target);
    } else if (e.key === 'Enter' && onactivate) {
      e.preventDefault();
      activate(row);
    }
  }
</script>

<table style:min-width={minWidth} style:--sticky-top={stickyTop}>
  <caption class="visually-hidden">{caption}</caption>
  <colgroup>
    {#each columns as column (column.key)}
      <col style:width={column.width} />
    {/each}
  </colgroup>
  <thead>
    <tr>
      {#each columns as column (column.key)}
        <th
          scope="col"
          class:num={column.numeric}
          aria-sort={column.sortable ? ariaSort(sort, column.key) : undefined}
          title={column.title}
        >
          {#if column.sortable && onsort}
            <button type="button" onclick={() => onsort(column.key)}>
              {#if sort?.key === column.key}
                <Icon name={sort.dir === 'asc' ? 'sort-asc' : 'sort-desc'} />
              {/if}
              <span>{column.label}</span>
            </button>
          {:else}
            <span class="label">{column.label}</span>
          {/if}
        </th>
      {/each}
    </tr>
  </thead>
  <tbody bind:this={tbody}>
    {#each rows as row, i (keyOf(row))}
      {@const key = keyOf(row)}
      <tr
        data-key={key}
        class:interactive={onactivate !== undefined}
        tabindex={i === activeIndex ? 0 : -1}
        aria-current={key === current ? 'true' : undefined}
        onclick={onactivate ? () => activate(row) : undefined}
        onkeydown={(e) => onKey(e, row, i)}
      >
        {#each columns as column (column.key)}
          {#if column.rowHeader}
            <th scope="row" class:num={column.numeric}>{@render cell(row, column)}</th>
          {:else}
            <td class:num={column.numeric}>{@render cell(row, column)}</td>
          {/if}
        {/each}
      </tr>
    {/each}
  </tbody>
</table>

<style>
  table {
    width: 100%;
    table-layout: fixed;
  }
  thead th {
    position: sticky;
    top: var(--sticky-top);
    z-index: 1;
    height: var(--row-h);
    padding: 0;
    background: var(--panel);
    border-bottom: 1px solid var(--rule);
    font-weight: 400;
    text-align: left;
  }
  thead button,
  .label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 100%;
    padding: 0 var(--space-3);
    background: transparent;
    border: 0;
    color: var(--text-3);
    font-size: var(--fs-2);
    white-space: nowrap;
  }
  thead th.num button,
  thead th.num .label {
    justify-content: flex-end;
  }
  thead button:hover {
    color: var(--amber);
  }
  th[aria-sort='ascending'] button,
  th[aria-sort='descending'] button {
    color: var(--amber);
  }
  tbody tr.interactive {
    cursor: pointer;
  }
  tbody tr.interactive:hover {
    background: var(--panel-raised);
  }
  tbody tr[aria-current='true'] {
    background: var(--amber-wash);
  }
  tbody tr[aria-current='true'] th {
    color: var(--amber);
  }
  tbody tr:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  td,
  tbody th {
    height: var(--row-h);
    padding: 0 var(--space-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
    text-align: left;
  }
  tbody th {
    font-weight: 700;
  }
  .num {
    text-align: right;
  }
</style>
