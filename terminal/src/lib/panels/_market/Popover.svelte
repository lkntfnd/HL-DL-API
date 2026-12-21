<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount, tick } from 'svelte';

  interface Props {
    /** Anchor point in px inside the nearest positioned ancestor. */
    x: number;
    y: number;
    title: string;
    /** Element that gets focus back when the popover closes by Escape or its close button. */
    returnTo: HTMLElement | null;
    onclose: () => void;
    children: Snippet;
  }

  let { x, y, title, returnTo, onclose, children }: Props = $props();

  const titleId = `popover-${Math.random().toString(36).slice(2, 9)}`;
  const GAP = 10;
  let box = $state<HTMLElement>();
  let width = $state(0);
  let height = $state(0);
  let bounds = $state({ width: 0, height: 0 });

  const left = $derived.by(() => {
    const right = x + GAP;
    if (right + width <= bounds.width) return right;
    return Math.max(0, Math.min(x - GAP - width, bounds.width - width));
  });
  const top = $derived(Math.max(0, Math.min(y - 12, bounds.height - height)));

  async function close(restore: boolean) {
    onclose();
    if (!restore) return;
    await tick();
    returnTo?.focus();
  }

  onMount(() => {
    const parent = box?.offsetParent as HTMLElement | null;
    const measure = () => {
      if (parent) bounds = { width: parent.clientWidth, height: parent.clientHeight };
    };
    measure();
    const ro = parent ? new ResizeObserver(measure) : null;
    if (parent) ro?.observe(parent);
    const first =
      box?.querySelector<HTMLElement>('.content [data-autofocus]') ??
      box?.querySelector<HTMLElement>(
        '.content :is(button:not([tabindex="-1"]), a[href], [tabindex="0"]), .close',
      );
    (first ?? box)?.focus();
    const outside = (e: PointerEvent) => {
      if (box && !box.contains(e.target as Node)) void close(false);
    };
    document.addEventListener('pointerdown', outside, true);
    return () => {
      ro?.disconnect();
      document.removeEventListener('pointerdown', outside, true);
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    void close(true);
  }

  function onfocusout(e: FocusEvent) {
    const next = e.relatedTarget as Node | null;
    if (next && box && !box.contains(next)) void close(false);
  }
</script>

<div
  class="popover"
  role="dialog"
  aria-modal="false"
  aria-labelledby={titleId}
  tabindex="-1"
  bind:this={box}
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:left="{left}px"
  style:top="{top}px"
  {onkeydown}
  {onfocusout}
>
  <header>
    <h3 id={titleId}>{title}</h3>
    <button type="button" class="close" aria-label="Close" onclick={() => close(true)}>
      <svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true">
        <path d="M1 1l8 8M9 1l-8 8" />
      </svg>
    </button>
  </header>
  <div class="content">
    {@render children()}
  </div>
</div>

<style>
  .popover {
    position: absolute;
    z-index: 5;
    display: flex;
    flex-direction: column;
    width: max-content;
    min-width: 20ch;
    max-width: 100%;
    max-height: 100%;
    background: var(--panel-raised);
    border: 1px solid var(--amber);
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .popover:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex: 0 0 auto;
    height: max(var(--bar-h), 24px);
    padding-left: var(--space-4);
    border-bottom: 1px solid var(--rule);
  }
  h3 {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--amber);
    font-size: var(--fs-2);
    font-weight: 700;
  }
  .close {
    display: grid;
    place-items: center;
    width: 24px;
    height: 100%;
    padding: 0;
    background: transparent;
    border: 0;
    color: var(--text-3);
  }
  .close:hover {
    background: var(--amber);
    color: var(--on-amber);
  }
  .close:hover:focus-visible {
    outline-color: var(--on-amber);
  }
  .close svg {
    stroke: currentColor;
    stroke-width: 1.5;
  }
  .content {
    min-height: 0;
    overflow: auto;
  }
</style>
