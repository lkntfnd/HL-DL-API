<script lang="ts">
  import { onMount } from 'svelte';
  import { complete, enterAction, type Completion } from '../command/complete';
  import { coinIndex, parseCommand } from '../command/parse';
  import { runCommand, type RunResult } from '../command/run';
  import { useResource } from '../data/resource.svelte';
  import { PRESET_NAMES, PRESETS } from '../state/presets';
  import { workspaces } from '../state/workspaces.svelte';
  import { escapeAction, tabAccepts } from './command-keys';
  import { ui } from './ui.svelte';

  const universe = useResource(() => ({ endpoint: '/api/universe' }), { everyMs: 60_000 });
  const coinList = $derived(universe.data ? Object.keys(universe.data.data) : []);
  const coins = $derived(coinList.length > 0 ? coinIndex(coinList) : null);
  const layouts = $derived([
    ...new Set([
      ...workspaces.workspaces.map((w) => w.name),
      ...PRESET_NAMES.map((p) => PRESETS[p].name),
    ]),
  ]);

  let input = $state<HTMLInputElement>();
  let value = $state('');
  let open = $state(false);
  let active = $state(-1);
  let result = $state<RunResult | null>(null);

  const completions = $derived<Completion[]>(
    open ? complete(value, { coins, coinList, layouts }) : [],
  );
  const expanded = $derived(completions.length > 0);
  const optionId = (i: number) => `cmd-option-${i}`;

  let spoken = $state('');
  $effect(() => {
    const r = result;
    const text = r ? (r.ok ? `Done: ${r.message}` : r.message) : '';
    spoken = '';
    if (text === '') return;
    const timer = setTimeout(() => (spoken = text), 60);
    return () => clearTimeout(timer);
  });

  onMount(() => {
    ui.commandInput = input ?? null;
    return () => {
      ui.commandInput = null;
    };
  });

  function accept(i: number) {
    const choice = completions[i];
    if (!choice) return;
    value = choice.value;
    active = -1;
  }

  let pending = false;

  async function go() {
    if (pending) return;
    const parsed = parseCommand(value, { coins });
    if (!parsed.ok) {
      result = { ok: false, message: parsed.error };
      open = false;
      input?.select();
      return;
    }
    const ran = runCommand(parsed.command);
    open = false;
    active = -1;
    let outcome: RunResult;
    if (ran instanceof Promise) {
      pending = true;
      outcome = await ran.finally(() => (pending = false));
    } else {
      outcome = ran;
    }
    result = outcome;
    if (outcome.ok) value = '';
    else input?.select();
  }

  function enter() {
    const action = enterAction(value, completions, active, { coins });
    active = -1;
    if ('fill' in action) {
      value = action.fill;
      open = false;
      result = {
        ok: false,
        message: `Press Enter again to run ${action.fill.trim().toUpperCase()}.`,
      };
      return;
    }
    value = action.run;
    void go();
  }

  function onkeydown(e: KeyboardEvent) {
    const count = completions.length;
    const state = {
      listOpen: expanded,
      moved: active >= 0,
      hasText: value !== '' || result !== null,
    };
    switch (e.key) {
      case 'ArrowDown':
        if (count === 0) return;
        e.preventDefault();
        active = (active + 1) % count;
        break;
      case 'ArrowUp':
        if (count === 0) return;
        e.preventDefault();
        active = active <= 0 ? count - 1 : active - 1;
        break;
      case 'Tab':
        if (!tabAccepts(state, e.shiftKey)) return;
        e.preventDefault();
        accept(active);
        break;
      case 'Enter':
        e.preventDefault();
        enter();
        break;
      case 'Escape':
        e.preventDefault();
        switch (escapeAction(state)) {
          case 'close-list':
            open = false;
            active = -1;
            break;
          case 'clear':
            value = '';
            result = null;
            break;
          case 'leave':
            ui.focusPanel(workspaces.active.focused);
            break;
        }
        break;
    }
  }
</script>

<form
  class="command"
  aria-label="Command line"
  onsubmit={(e) => {
    e.preventDefault();
    enter();
  }}
>
  <label class="visually-hidden" for="command-input">Command</label>
  <input
    bind:this={input}
    bind:value
    id="command-input"
    type="text"
    role="combobox"
    autocomplete="off"
    autocapitalize="characters"
    spellcheck="false"
    aria-autocomplete="list"
    aria-expanded={expanded}
    aria-controls="command-completions"
    aria-activedescendant={expanded && active >= 0 ? optionId(active) : undefined}
    aria-describedby="command-result"
    placeholder="Coin and function, then Enter: BTC LIQ. HELP lists all."
    oninput={() => {
      open = true;
      active = -1;
      result = null;
    }}
    onblur={() => {
      open = false;
      active = -1;
      result = null;
    }}
    onfocus={() => (open = value !== '')}
    {onkeydown}
  />
  <button type="submit" class="go">GO</button>
  <ul id="command-completions" role="listbox" aria-label="Completions" hidden={!expanded}>
    {#each completions as completion, i (`${completion.kind}:${completion.value}`)}
      <li
        id={optionId(i)}
        role="option"
        aria-selected={i === active}
        onpointerdown={(e) => {
          e.preventDefault();
          accept(i);
          input?.focus();
        }}
      >
        <span class="label">{completion.label}</span>
        <span class="detail">{completion.detail}</span>
      </li>
    {/each}
  </ul>
  <p class="visually-hidden" role="status">
    {#if expanded}{completions.length}
      {completions.length === 1 ? 'completion' : 'completions'}. Up and Down to choose.{/if}
  </p>
  <p id="command-result" class="visually-hidden" aria-live="polite">
    {spoken}
  </p>
  {#if result && !result.ok && !expanded}
    <p class="result" aria-hidden="true">{result.message}</p>
  {/if}
</form>

<style>
  .command {
    position: relative;
    display: flex;
    align-items: stretch;
    min-width: 0;
    height: 100%;
    border: 1px solid var(--amber);
    background: var(--ground);
  }
  input {
    flex: 1 1 auto;
    min-width: 0;
    padding: 0 var(--space-4);
    background: transparent;
    border: 0;
    color: var(--amber);
    font-weight: 700;
    text-transform: uppercase;
  }
  input::placeholder {
    color: var(--text-3);
    font-weight: 400;
    text-transform: none;
  }
  input:focus-visible {
    outline: none;
  }
  .command:has(input:focus-visible) {
    outline: 2px solid var(--text);
    outline-offset: 1px;
  }
  .go {
    flex: 0 0 auto;
    padding: 0 var(--space-5);
    background: var(--amber);
    color: var(--on-amber);
    border: 0;
    font-weight: 700;
  }
  .go:hover {
    background: var(--amber-hover);
  }
  .go:active {
    background: var(--amber-pressed);
  }
  .go:focus-visible {
    outline: 2px solid var(--on-amber);
    outline-offset: -4px;
  }
  .result {
    position: absolute;
    top: 100%;
    left: -1px;
    right: -1px;
    z-index: var(--z-listbox);
    margin: 0;
    padding: var(--space-2) var(--space-4);
    background: var(--panel-raised);
    border: 1px solid var(--amber);
    border-top: 0;
    color: var(--text);
    pointer-events: none;
  }
  ul {
    position: absolute;
    top: 100%;
    left: -1px;
    right: -1px;
    z-index: var(--z-listbox);
    margin: 0;
    padding: 0;
    list-style: none;
    background: var(--panel-raised);
    border: 1px solid var(--amber);
    border-top: 0;
  }
  ul[hidden] {
    display: none;
  }
  li {
    display: flex;
    gap: var(--space-5);
    padding: 0 var(--space-4);
    line-height: var(--row-h);
    cursor: pointer;
  }
  li[aria-selected='true'] {
    background: var(--amber);
    color: var(--on-amber);
  }
  li[aria-selected='true'] .detail {
    color: var(--on-amber);
  }
  li:hover:not([aria-selected='true']) {
    background: var(--amber-wash);
  }
  .label {
    min-width: 10ch;
    font-weight: 700;
  }
  .detail {
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
