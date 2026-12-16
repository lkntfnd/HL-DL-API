<script lang="ts">
  import PanelFrame from '../panels/PanelFrame.svelte';
  import { panelComponents } from '../panels/load.svelte';
  import type { PanelInstance } from '../state/workspace';

  let {
    panel,
    symbol,
    focused,
  }: { panel: PanelInstance; symbol: string | null; focused: boolean } = $props();

  const Loaded = $derived(panelComponents.loaded[panel.kind]);
  const failure = $derived(panelComponents.failed[panel.kind]);

  $effect(() => {
    panelComponents.ensure(panel.kind);
  });
</script>

{#if Loaded}
  <Loaded {panel} {symbol} {focused} />
{:else}
  <PanelFrame
    {panel}
    {symbol}
    {focused}
    body={failure ? { kind: 'error', message: failure } : { kind: 'loading', what: 'the function' }}
  />
{/if}
