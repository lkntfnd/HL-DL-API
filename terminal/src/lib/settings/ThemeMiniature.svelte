<script lang="ts">
  let { id }: { id: string } = $props();

  const candles: [open: number, close: number, low: number, high: number][] = [
    [40, 52, 34, 58],
    [52, 47, 42, 56],
    [47, 60, 45, 66],
    [60, 71, 57, 75],
    [71, 64, 60, 74],
    [64, 58, 52, 67],
    [58, 69, 55, 72],
    [69, 80, 66, 86],
  ];
  const tape: [side: 'up' | 'down', size: string, heat: number][] = [
    ['up', '+2.4M', 6],
    ['down', '-860K', 4],
    ['up', '+310K', 2],
    ['down', '-1.1M', 5],
    ['up', '+95K', 1],
  ];
</script>

<div class="mini" data-theme={id} aria-hidden="true">
  <div class="head">
    <span class="cmd">BTC LIQ</span>
    <span class="tab on">OVR</span>
    <span class="tab">LIQ</span>
  </div>
  <div class="body">
    <div class="panel focused">
      <div class="bar"><b>CHART</b> BTC <i class="chip" data-link="amber">A</i></div>
      <div class="plot">
        <span class="band" style:bottom="62%" style:--h="var(--heat-5)"></span>
        <span class="band" style:bottom="30%" style:--h="var(--heat-3)"></span>
        {#each candles as [open, close, low, high], i (i)}
          <span
            class="wick"
            class:down={close < open}
            style:left="{6 + i * 11.5}%"
            style:bottom="{low}%"
            style:height="{high - low}%"
          ></span>
          <span
            class="candle"
            class:down={close < open}
            style:left="{4 + i * 11.5}%"
            style:bottom="{Math.min(open, close)}%"
            style:height="{Math.max(3, Math.abs(close - open))}%"
          ></span>
        {/each}
      </div>
    </div>
    <div class="panel">
      <div class="bar"><b>LIQ</b> <i class="chip" data-link="cyan">C</i></div>
      <div class="rows">
        {#each tape as [side, size, heat], i (i)}
          <div class="row">
            <span class={side}>{size}</span>
            <span class="heat" style:--h="var(--heat-{heat})" style:width="{heat * 14}%"></span>
          </div>
        {/each}
        <div class="row muted"><span class="t2">ETH</span><span class="t3">12s</span></div>
      </div>
    </div>
  </div>
  <div class="status">
    <span class="live">LIVE</span>
    <span class="chips">
      <i data-link="amber"></i><i data-link="cyan"></i><i data-link="magenta"></i><i
        data-link="lime"
      ></i>
    </span>
  </div>
</div>

<style>
  .mini {
    display: grid;
    grid-template-rows: auto 1fr auto;
    height: 100%;
    background: var(--ground);
    color: var(--text);
    font-size: 9px;
    line-height: 1.3;
    overflow: hidden;
    user-select: none;
  }
  .head {
    display: flex;
    gap: 3px;
    padding: 3px;
    border-bottom: 1px solid var(--rule);
  }
  .cmd {
    flex: 1;
    padding: 0 3px;
    border: 1px solid var(--amber);
    color: var(--amber);
    font-weight: 700;
  }
  .tab {
    padding: 0 3px;
    border: 1px solid var(--rule);
    color: var(--text-2);
  }
  .tab.on {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  .body {
    display: grid;
    grid-template-columns: 1.5fr 1fr;
    gap: 2px;
    padding: 2px;
    min-height: 0;
  }
  .panel {
    display: grid;
    grid-template-rows: auto 1fr;
    min-height: 0;
    background: var(--panel);
    border: 1px solid var(--rule);
  }
  .panel.focused {
    border-color: var(--amber-dim);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 3px;
    padding: 0 3px;
    background: var(--amber-wash);
    color: var(--amber);
    white-space: nowrap;
  }
  .focused .bar {
    background: var(--amber);
    color: var(--on-amber);
  }
  i {
    font-style: normal;
  }
  .chip {
    margin-left: auto;
    padding: 0 2px;
    color: var(--on-amber);
    font-weight: 700;
  }
  [data-link='amber'] {
    background: var(--link-amber);
  }
  [data-link='cyan'] {
    background: var(--link-cyan);
  }
  [data-link='magenta'] {
    background: var(--link-magenta);
  }
  [data-link='lime'] {
    background: var(--link-lime);
  }
  .plot {
    position: relative;
    min-height: 0;
  }
  .band {
    position: absolute;
    left: 0;
    right: 0;
    height: 9%;
    background: var(--h);
    opacity: 0.35;
  }
  .wick,
  .candle {
    position: absolute;
    background: var(--up);
  }
  .wick {
    width: 1px;
  }
  .candle {
    width: 6%;
  }
  .down {
    background: var(--down);
  }
  .rows {
    display: grid;
    align-content: start;
    gap: 1px;
    padding: 2px 3px;
  }
  .row {
    display: grid;
    grid-template-columns: 4.5ch 1fr;
    align-items: center;
    gap: 3px;
  }
  .row .up {
    color: var(--up);
    background: none;
  }
  .row .down {
    color: var(--down);
    background: none;
  }
  .heat {
    height: 4px;
    background: var(--h);
  }
  .t2 {
    color: var(--text-2);
  }
  .t3 {
    color: var(--text-3);
  }
  .status {
    display: flex;
    justify-content: space-between;
    padding: 1px 3px;
    border-top: 1px solid var(--rule);
    color: var(--text-2);
  }
  .live {
    color: var(--amber);
  }
  .chips {
    display: flex;
    gap: 2px;
    align-items: center;
  }
  .chips i {
    width: 6px;
    height: 6px;
  }
</style>
