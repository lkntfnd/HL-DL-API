<script lang="ts">
  import { price, usd } from '../../format';
  import { cumulativeLabel, type Band } from './bands';

  let { band, fit = false }: { band: Band; fit?: boolean } = $props();
</script>

<span class="range">{price(band.low)}–{price(band.high)}</span>
<span><b>LONG</b>{usd(band.longUsd)}</span>
<span><b>SHORT</b>{usd(band.shortUsd)}</span>
<span data-fit={fit ? 2 : undefined}><b>{cumulativeLabel(band)}</b>{usd(band.cum)}</span>
<span data-fit={fit ? 1 : undefined}><b>POS</b>{band.positions}</span>

<style>
  span {
    flex-shrink: 0;
  }
  b {
    margin-right: var(--space-2);
    color: var(--text-3);
    font-weight: 400;
  }
  .range {
    color: var(--amber);
  }
</style>
