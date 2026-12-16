<script lang="ts">
  import { panelDef } from '../panels/registry';
  import { leaves, type LayoutNode } from '../state/layout';
  import { effectiveSymbol, type Workspace } from '../state/workspace';
  import LayoutView from './LayoutView.svelte';
  import PanelHost from './PanelHost.svelte';
  import Splitter from './Splitter.svelte';

  interface Props {
    node: LayoutNode;
    path: readonly number[];
    ws: Workspace;
  }

  let { node, path, ws }: Props = $props();
  let container = $state<HTMLElement>();

  function names(child: LayoutNode | undefined): string {
    if (!child) return '';
    return leaves(child)
      .map((id) => ws.panels[id])
      .filter((p) => p !== undefined)
      .map((p) => panelDef(p.kind).mnemonic)
      .join(', ');
  }
</script>

{#if node.type === 'leaf'}
  {@const panel = ws.panels[node.panelId]}
  {#if panel}
    <PanelHost {panel} symbol={effectiveSymbol(ws, panel)} focused={ws.focused === panel.id} />
  {/if}
{:else}
  <div class="split {node.dir}" bind:this={container}>
    {#each node.children as child, i (leaves(child)[0])}
      {#if i > 0}
        <Splitter
          dir={node.dir}
          {path}
          index={i - 1}
          sizes={node.sizes}
          {container}
          label="Resize {names(node.children[i - 1])} and {names(child)}"
        />
      {/if}
      <div class="cell" class:leaf={child.type === 'leaf'} style:--grow={node.sizes[i]}>
        <LayoutView node={child} path={[...path, i]} {ws} />
      </div>
    {/each}
  </div>
{/if}

<style>
  .split {
    display: flex;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
  }
  .split.row {
    flex-direction: row;
  }
  .split.col {
    flex-direction: column;
  }
  .cell {
    flex: var(--grow) 1 0;
    min-width: 0;
    min-height: 0;
    display: flex;
  }

  @media (max-width: 899px) {
    .split.row,
    .split.col {
      flex-direction: column;
      gap: var(--space-1);
      height: auto;
    }
    .cell {
      flex: none;
    }
    .cell.leaf {
      height: 60svh;
      min-height: 16rem;
    }
  }
</style>
