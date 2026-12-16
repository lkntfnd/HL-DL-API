<script lang="ts">
  import type { SplitDir } from '../state/layout';
  import { workspaces } from '../state/workspaces.svelte';

  interface Props {
    dir: SplitDir;
    path: readonly number[];
    index: number;
    sizes: readonly number[];
    container: HTMLElement | undefined;
  }

  let { dir, path, index, sizes, container }: Props = $props();

  const position = $derived(Math.round(sizes.slice(0, index + 1).reduce((a, b) => a + b, 0) * 100));
  const orientation = $derived(dir === 'row' ? 'vertical' : 'horizontal');
  const STEP = 0.02;

  let dragging = $state(false);
  let last = 0;

  function axis(e: PointerEvent): number {
    return dir === 'row' ? e.clientX : e.clientY;
  }

  function extent(): number {
    if (!container) return 0;
    return dir === 'row' ? container.clientWidth : container.clientHeight;
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging = true;
    last = axis(e);
  }

  function onpointermove(e: PointerEvent) {
    if (!dragging) return;
    const size = extent();
    if (size === 0) return;
    const now = axis(e);
    workspaces.resize(path, index, (now - last) / size);
    last = now;
  }

  function onpointerup(e: PointerEvent) {
    dragging = false;
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
  }

  function onkeydown(e: KeyboardEvent) {
    const back = dir === 'row' ? 'ArrowLeft' : 'ArrowUp';
    const forward = dir === 'row' ? 'ArrowRight' : 'ArrowDown';
    const step = e.shiftKey ? STEP * 5 : STEP;
    let delta: number | null = null;
    if (e.key === back) delta = -step;
    else if (e.key === forward) delta = step;
    else if (e.key === 'Home') delta = -1;
    else if (e.key === 'End') delta = 1;
    if (delta === null) return;
    e.preventDefault();
    workspaces.resize(path, index, delta);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="splitter {dir}"
  class:dragging
  role="separator"
  tabindex="0"
  aria-label="Resize panels"
  aria-orientation={orientation}
  aria-valuenow={position}
  aria-valuemin={0}
  aria-valuemax={100}
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  {onkeydown}
></div>

<style>
  .splitter {
    flex: 0 0 auto;
    position: relative;
    z-index: var(--z-splitter);
    background: var(--ground);
    touch-action: none;
  }
  .splitter.row {
    width: 4px;
    cursor: col-resize;
  }
  .splitter.col {
    height: 4px;
    cursor: row-resize;
  }
  .splitter:hover,
  .splitter.dragging {
    background: var(--amber-dim);
  }
  .splitter:focus-visible {
    outline: none;
    background: var(--amber);
  }
</style>
