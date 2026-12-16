<script lang="ts">
  import type { components } from '../../api/schema';
  import { MIN_SAMPLES, SIGNAL_LABEL, Z_RANGE, zPosition } from './hlp';

  let { sentiment }: { sentiment: components['schemas']['HlpSentiment'] } = $props();

  const TICKS = Array.from({ length: 2 * Z_RANGE + 1 }, (_, i) => i - Z_RANGE);
  const pos = $derived(zPosition(sentiment.z_score));
  const zText = $derived(
    `${sentiment.z_score < 0 ? '−' : sentiment.z_score > 0 ? '+' : ''}${Math.abs(sentiment.z_score).toFixed(2)}`,
  );
  const tick = (t: number) => (t === 0 ? '0' : t < 0 ? `−${-t}` : `+${t}`);
  const at = (t: number) => `${((t + Z_RANGE) / (2 * Z_RANGE)) * 100}%`;
</script>

<div class="zscale">
  <p class="reading">
    <strong>{SIGNAL_LABEL[sentiment.signal]}</strong>
    <span>z {zText}</span>
    <span>{sentiment.percentile.toFixed(1)} PCTL</span>
    <span class="muted">{sentiment.samples} samples over {sentiment.window_hours}H</span>
    {#if sentiment.samples < MIN_SAMPLES}
      <span class="muted">z needs {MIN_SAMPLES} samples</span>
    {/if}
  </p>
  <div
    class="scale"
    role="img"
    aria-label="HLP net delta z-score {zText} on a scale from −{Z_RANGE} to +{Z_RANGE}. Negative means retail is long."
  >
    <div class="track">
      <span class="band lo" style:width={at(-2)}></span>
      <span class="band hi" style:left={at(2)}></span>
      {#each TICKS as t (t)}
        <span class="tick" class:zero={t === 0} style:left={at(t)}></span>
      {/each}
      <span class="marker" style:left="{pos.fraction * 100}%">
        <span class="flag" class:clip={pos.clipped}>
          {pos.clipped ? `${zText} off scale` : zText}
        </span>
      </span>
    </div>
    <div class="labels" aria-hidden="true">
      {#each TICKS as t (t)}
        <span style:left={at(t)}>{tick(t)}</span>
      {/each}
    </div>
    <div class="ends" aria-hidden="true">
      <span>RETAIL LONG</span>
      <span>RETAIL SHORT</span>
    </div>
  </div>
</div>

<style>
  .zscale {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4) var(--space-4);
  }
  .reading {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-5);
    color: var(--text-2);
  }
  strong {
    color: var(--text);
  }
  .scale {
    padding: var(--space-6) var(--space-5) 0;
  }
  .track {
    position: relative;
    height: 10px;
    border-top: 1px solid var(--rule-strong);
  }
  .band {
    position: absolute;
    top: 0;
    bottom: 0;
    background: var(--panel-raised);
  }
  .band.lo {
    left: 0;
  }
  .band.hi {
    right: 0;
  }
  .tick {
    position: absolute;
    top: -1px;
    width: 1px;
    height: 6px;
    background: var(--rule-strong);
  }
  .tick.zero {
    height: 10px;
    background: var(--text-3);
  }
  .marker {
    position: absolute;
    top: -12px;
    width: 2px;
    height: 22px;
    margin-left: -1px;
    background: var(--amber);
  }
  .flag {
    position: absolute;
    bottom: 100%;
    left: 50%;
    transform: translateX(-50%);
    padding: 0 var(--space-2);
    color: var(--amber);
    font-size: var(--fs-2);
    font-weight: 700;
    white-space: nowrap;
  }
  .labels {
    position: relative;
    height: var(--row-h);
    color: var(--text-3);
    font-size: var(--fs-1);
  }
  .labels span {
    position: absolute;
    transform: translateX(-50%);
  }
  .ends {
    display: flex;
    justify-content: space-between;
    color: var(--text-3);
    font-size: var(--fs-1);
  }
</style>
