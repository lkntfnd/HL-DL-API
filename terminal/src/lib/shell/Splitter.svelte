<script lang="ts">
  import { MIN_SIZE, type SplitDir } from '../state/layout';
  import { workspaces } from '../state/workspaces.svelte';

  interface Props {
    dir: SplitDir;
    path: readonly number[];
    index: number;
    sizes: readonly number[];
    container: HTMLElement | undefined;
    label: string;
  }

  let { dir, path, index, sizes, container, label }: Props = $props();

  const sum = (parts: readonly number[]) => parts.reduce((a, b) => a + b, 0);
  const before = $derived(sum(sizes.slice(0, index)));
  const pair = $derived((sizes[index] ?? 0) + (sizes[index + 1] ?? 0));
  const position = $derived(Math.round((before + (sizes[index] ?? 0)) * 100));
  const min = $derived(Math.round((before + MIN_SIZE) * 100));
  const max = $derived(Math.round((before + pair - MIN_SIZE) * 100));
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
  aria-label={label}
  aria-orientation={orientation}
  aria-valuenow={position}
  aria-valuemin={min}
  aria-valuemax={max}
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
  .splitter::after {
    content: '';
    position: absolute;
  }
  .splitter.row::after {
    inset: 0 -4px;
  }
  .splitter.col::after {
    inset: -4px 0;
  }
  .splitter:hover,
  .splitter.dragging {
    background: var(--amber-dim);
  }
  .splitter:focus-visible {
    outline: none;
    background: var(--amber);
  }

  @media (max-width: 899px) {
    .splitter {
      display: none;
    }
  }
</style>
