<script lang="ts">
  import { tick } from 'svelte';
  import type { NewTemplate } from '../state/manage';
  import { PRESET_NAMES, PRESETS } from '../state/presets';
  import Icon from '../ui/Icon.svelte';

  interface Props {
    onpick: (template: NewTemplate) => void;
  }

  let { onpick }: Props = $props();

  const items: { template: NewTemplate; label: string; detail: string }[] = [
    ...PRESET_NAMES.map((p) => ({ template: p, label: PRESETS[p].name, detail: 'preset' })),
    { template: 'blank', label: 'Blank', detail: 'one quote monitor' },
    { template: 'custom', label: 'Custom', detail: 'empty, pick panels' },
  ];

  let open = $state(false);
  let root = $state<HTMLElement>();
  let trigger = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();

  const itemEls = () => [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

  async function show(last = false) {
    open = true;
    await tick();
    const els = itemEls();
    (last ? els.at(-1) : els[0])?.focus();
  }

  function hide(returnFocus: boolean) {
    open = false;
    if (returnFocus) trigger?.focus();
  }

  function pick(template: NewTemplate) {
    hide(true);
    onpick(template);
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
      hide(false);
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

<div class="new" bind:this={root}>
  <button
    type="button"
    class="plus"
    bind:this={trigger}
    aria-label="New workspace"
    title="New workspace"
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={() => (open ? hide(false) : void show())}
    onkeydown={onTriggerKey}
  >
    <Icon name="plus" />
  </button>
  {#if open}
    <div
      class="menu"
      role="menu"
      aria-label="New workspace"
      tabindex="-1"
      bind:this={menu}
      onkeydown={onMenuKey}
    >
      {#each items as item (item.label)}
        <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(item.template)}>
          <span class="label">{item.label}</span>
          <span class="detail">{item.detail}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .new {
    position: relative;
    display: flex;
    flex: 0 0 auto;
  }
  .plus {
    display: grid;
    place-items: center;
    min-width: 24px;
    min-height: 24px;
    padding: 0;
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--text-2);
  }
  .plus:hover,
  .plus[aria-expanded='true'] {
    color: var(--amber);
    border-color: var(--amber-dim);
  }
  .menu {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: var(--z-listbox);
    display: grid;
    min-width: 22ch;
    background: var(--panel-raised);
    border: 1px solid var(--amber);
  }
  .menu button {
    display: flex;
    gap: var(--space-5);
    justify-content: space-between;
    padding: 0 var(--space-4);
    background: transparent;
    border: 0;
    color: var(--text);
    line-height: var(--row-h);
    text-align: left;
  }
  .menu button:hover,
  .menu button:focus-visible {
    background: var(--amber);
    color: var(--on-amber);
    outline-color: var(--on-amber);
    outline-offset: -2px;
  }
  .label {
    font-weight: 700;
  }
  .detail {
    color: var(--text-2);
  }
  .menu button:hover .detail,
  .menu button:focus-visible .detail {
    color: inherit;
  }
</style>
