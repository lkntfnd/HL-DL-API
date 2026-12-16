<script lang="ts">
  import { price, signedUsd, usd } from '../../format';
  import type { BucketReadout } from './profile';

  let { bucket, fit = false }: { bucket: BucketReadout; fit?: boolean } = $props();
</script>

<span class="range">{price(bucket.low)}–{price(bucket.high)}</span>
<span><b>BUY</b>{usd(bucket.buyUsd)}</span>
<span><b>SELL</b>{usd(bucket.sellUsd)}</span>
<span data-fit={fit ? 2 : undefined}><b>NET</b>{signedUsd(bucket.netUsd)}</span>
<span data-fit={fit ? 1 : undefined}><b>SHARE</b>{(bucket.share * 100).toFixed(1)}%</span>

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
