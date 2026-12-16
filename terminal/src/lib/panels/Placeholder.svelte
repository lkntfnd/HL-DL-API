<script lang="ts">
  import type { PanelProps, Settings } from './define';
  import type { PanelInstance } from '../state/workspace';
  import PanelFrame from './PanelFrame.svelte';
  import { panelDef } from './registry';

  let { panel, symbol, focused }: PanelProps<string, Settings> = $props();
  const instance = $derived(panel as PanelInstance);
  const def = $derived(panelDef(instance.kind));
</script>

<PanelFrame
  panel={instance}
  {symbol}
  {focused}
  body={{
    kind: 'empty',
    message: `${def.title} (${def.mnemonic}) is not built yet. Replace this panel with WATCH or LIQ, or split it and open another function.`,
  }}
/>
