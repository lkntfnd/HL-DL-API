<script lang="ts">
  import { previewTheme, setTheme, theme, THEMES } from '../theme/theme.svelte';
  import { themeName } from '../theme/themes';
  import ThemeMiniature from './ThemeMiniature.svelte';

  interface Props {
    labelledby: string;
    /** Only these theme ids, in this order; all themes when absent. */
    only?: readonly string[];
    compact?: boolean;
  }

  let { labelledby, only, compact = false }: Props = $props();

  const list = $derived(only ? THEMES.filter((t) => only.includes(t.id)) : THEMES);
  let group = $state<HTMLElement>();
  let announcement = $state('');

  const cards = () => [...(group?.querySelectorAll<HTMLElement>('[role="radio"]') ?? [])];

  $effect(() => () => previewTheme(null));

  function choose(id: string) {
    setTheme(id);
    announcement = `${themeName(id)} theme applied.`;
  }

  function onfocusin(e: FocusEvent) {
    const id = (e.target as HTMLElement).dataset['themeId'];
    if (!id) return;
    previewTheme(id);
    announcement = id === theme.id ? '' : `Previewing ${themeName(id)}. Enter applies it.`;
  }

  function onfocusout(e: FocusEvent) {
    if (!group?.contains(e.relatedTarget as Node | null)) previewTheme(null);
  }

  function columns(): number {
    const els = cards();
    const top = els[0]?.offsetTop;
    const n = els.filter((el) => el.offsetTop === top).length;
    return Math.max(1, n);
  }

  function onkeydown(e: KeyboardEvent) {
    const els = cards();
    const at = els.indexOf(document.activeElement as HTMLElement);
    if (at === -1) return;
    if (e.key === 'Escape' && theme.preview !== null) {
      e.preventDefault();
      e.stopPropagation();
      previewTheme(null);
      announcement = `Preview cancelled. ${themeName(theme.id)} stays.`;
      els.find((el) => el.dataset['themeId'] === theme.id)?.focus();
      return;
    }
    const step: Record<string, number> = {
      ArrowRight: 1,
      ArrowLeft: -1,
      ArrowDown: columns(),
      ArrowUp: -columns(),
    };
    let next: number | null = null;
    if (e.key in step) next = Math.max(0, Math.min(els.length - 1, at + step[e.key]!));
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = els.length - 1;
    if (next === null) return;
    e.preventDefault();
    els[next]?.focus();
  }
</script>

<div
  class="gallery"
  class:compact
  role="radiogroup"
  aria-labelledby={labelledby}
  aria-describedby="{labelledby}-hint"
  tabindex="-1"
  bind:this={group}
  {onfocusin}
  {onfocusout}
  {onkeydown}
>
  {#each list as def (def.id)}
    <button
      type="button"
      role="radio"
      class="card"
      data-theme-id={def.id}
      aria-checked={theme.id === def.id}
      aria-label="{def.name}{theme.id === def.id ? ' IN USE' : ''}, {def.scheme}. {def.note}"
      tabindex={theme.id === def.id || (!list.some((t) => t.id === theme.id) && def === list[0])
        ? 0
        : -1}
      onclick={() => choose(def.id)}
    >
      <span class="preview"><ThemeMiniature id={def.id} /></span>
      <span class="name">
        {def.name}
        {#if theme.id === def.id}<span class="in-use">IN USE</span>{/if}
      </span>
      {#if !compact}
        <span class="note">{def.scheme === 'light' ? 'Light. ' : 'Dark. '}{def.note}</span>
      {/if}
    </button>
  {/each}
</div>
<p class="hint" id="{labelledby}-hint">
  Arrow keys preview a theme across the whole terminal; Enter, Space or a click applies it.
</p>
<p class="visually-hidden" role="status">{announcement}</p>

<style>
  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(13.5rem, 1fr));
    gap: var(--space-5);
    max-width: 72rem;
  }
  .gallery.compact {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 15rem), 1fr));
    gap: var(--space-4);
  }
  .gallery:focus {
    outline: none;
  }
  .card {
    display: grid;
    grid-template-rows: auto auto 1fr;
    align-content: start;
    gap: var(--space-2);
    padding: var(--space-2);
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--text);
    text-align: left;
  }
  .card:hover {
    border-color: var(--amber-dim);
  }
  @media (forced-colors: active) {
    .card[aria-checked='true'] {
      outline: 2px solid Highlight;
    }
  }
  .card[aria-checked='true'] {
    padding: calc(var(--space-2) - 1px);
    border: 2px solid var(--amber);
  }
  .card:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .preview {
    display: block;
    height: 7.5rem;
    border: 1px solid var(--rule);
  }
  .compact .preview {
    height: 5.5rem;
  }
  .name {
    display: flex;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 0 var(--space-1);
    font-weight: 700;
  }
  .in-use {
    color: var(--amber);
    font-size: var(--fs-2);
  }
  .note {
    padding: 0 var(--space-1);
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .hint {
    margin-top: var(--space-4);
    color: var(--text-3);
    font-size: var(--fs-2);
  }
</style>
