<script lang="ts" generics="T extends string">
  import { tick, type Snippet } from 'svelte';
  import type { MenuItem } from './menu';

  interface Props {
    label: string;
    children: Snippet;
    items: readonly MenuItem<T>[];
    onpick: (id: T) => void;
  }

  let { label, children, items, onpick }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLElement>();
  let trigger = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();
  let flip = $state(false);

  const itemEls = () => [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

  async function show(last = false) {
    open = true;
    flip = false;
    await tick();
    if (menu && menu.getBoundingClientRect().right > document.documentElement.clientWidth) {
      flip = true;
    }
    const els = itemEls();
    (last ? els.at(-1) : els[0])?.focus();
  }

  function hide(returnFocus: boolean) {
    open = false;
    if (returnFocus) trigger?.focus();
  }

  function pick(item: MenuItem<T>) {
    if (item.disabled) return;
    hide(true);
    onpick(item.id);
  }

  function onTriggerKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    void show(e.key === 'ArrowUp');
  }

  function onMenuKey(e: KeyboardEvent) {
    const els = itemEls();
    const at = els.indexOf(document.activeElement as HTMLElement);
    let next: number | null = null;
    if (e.key === 'ArrowDown') next = (at + 1) % els.length;
    else if (e.key === 'ArrowUp') next = (at - 1 + els.length) % els.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = els.length - 1;
    else if (e.key === 'Escape') {
      e.preventDefault();
      hide(true);
      return;
    } else if (e.key === 'Tab') {
      hide(true);
      return;
    }
    if (next === null) return;
    e.preventDefault();
    els[next]?.focus();
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (open && !root?.contains(e.target as Node)) hide(false);
  }}
/>

<div class="menu-button" bind:this={root}>
  <button
    type="button"
    class="trigger"
    bind:this={trigger}
    aria-label={label}
    title={label}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={() => (open ? hide(false) : void show())}
    onkeydown={onTriggerKey}
  >
    {@render children()}
  </button>
  {#if open}
    <div
      class="menu"
      class:flip
      role="menu"
      aria-label={label}
      tabindex="-1"
      bind:this={menu}
      onkeydown={onMenuKey}
    >
      {#each items as item (item.id)}
        <button
          type="button"
          role="menuitem"
          tabindex="-1"
          aria-disabled={item.disabled ? 'true' : undefined}
          onclick={() => pick(item)}
        >
          <span class="label">{item.label}</span>
          {#if item.detail}<span class="detail">{item.detail}</span>{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .menu-button {
    position: relative;
    display: flex;
    flex: 0 0 auto;
  }
  .trigger {
    display: grid;
    place-items: center;
    min-width: 24px;
    min-height: 24px;
    padding: 0;
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--text-2);
  }
  .trigger:hover,
  .trigger[aria-expanded='true'] {
    color: var(--amber);
    border-color: var(--amber-dim);
  }
  .menu {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: var(--z-listbox);
    display: grid;
    min-width: max-content;
    background: var(--panel-raised);
    border: 1px solid var(--amber);
  }
  .menu.flip {
    right: 0;
    left: auto;
  }
  .menu button {
    display: flex;
    gap: var(--space-5);
    justify-content: space-between;
    align-items: center;
    min-height: 24px;
    padding: 0 var(--space-4);
    white-space: nowrap;
    background: transparent;
    border: 0;
    color: var(--text);
    line-height: var(--row-h);
    text-align: left;
  }
  .menu button[aria-disabled='true'] {
    color: var(--text-3);
  }
  .menu button:not([aria-disabled='true']):hover,
  .menu button:focus-visible {
    background: var(--amber);
    color: var(--on-amber);
    outline-color: var(--on-amber);
    outline-offset: -2px;
  }
  @media (pointer: coarse) {
    .trigger {
      min-width: 44px;
      min-height: 44px;
    }
    .menu button {
      min-height: 44px;
    }
  }
  @media (forced-colors: active) {
    .menu button:focus-visible {
      outline: 2px solid Highlight;
    }
  }
  .label {
    font-weight: 700;
  }
  .detail {
    color: var(--text-2);
  }
  .menu button:not([aria-disabled='true']):hover .detail,
  .menu button:focus-visible .detail {
    color: inherit;
  }
</style>
