<script lang="ts">
  import { onMount } from 'svelte';
  import { auth } from '../state/auth.svelte';

  let { changing = false, oncancel }: { changing?: boolean; oncancel?: () => void } = $props();

  let key = $state('');
  let remember = $state(false);
  let checking = $state(false);
  let problem = $state<string | null>(null);
  let input = $state<HTMLInputElement>();
  const origin = typeof window === 'undefined' ? '' : window.location.origin;
  const notice = $derived(auth.state.phase === 'signed-out' ? auth.state.message : null);

  onMount(() => input?.focus());

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (checking) return;
    const candidate = key.trim();
    if (candidate === '') {
      problem = 'Enter the API key that your hldl-server accepts.';
      input?.focus();
      return;
    }
    const keep = remember;
    checking = true;
    problem = await auth.verify(candidate);
    checking = false;
    if (problem === null) {
      auth.accept(candidate, keep);
      key = '';
      oncancel?.();
    } else {
      input?.focus();
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key !== 'Escape' || !changing || checking) return;
    e.preventDefault();
    oncancel?.();
  }}
/>

<main class="gate">
  <form class="card" onsubmit={submit} aria-labelledby="gate-title" aria-busy={checking} novalidate>
    <h1 id="gate-title">HL-DL-API TERMINAL <span>SIGN IN</span></h1>
    <div class="fields">
      <p>
        Enter an API key issued by your hldl-server. <code>hldl-server keygen</code> prints a new
        key and the hash to configure. The key is sent only to {origin} in the
        <code>X-API-Key</code> header.
      </p>
      {#if notice && !changing && !problem}
        <p class="notice" role="status">{notice}</p>
      {/if}
      <label for="api-key">API key</label>
      <input
        bind:this={input}
        bind:value={key}
        id="api-key"
        type="password"
        autocomplete="off"
        spellcheck="false"
        aria-invalid={problem !== null}
        aria-describedby={problem ? 'key-problem' : undefined}
        readonly={checking}
        oninput={() => (problem = null)}
      />
      <label class="check">
        <input type="checkbox" bind:checked={remember} disabled={checking} />
        Remember on this device
      </label>
      <p class="hint">
        {remember
          ? 'The key is kept in this browser until you type LOGOUT.'
          : 'The key is forgotten when this tab closes.'}
      </p>
      {#if problem}
        <p id="key-problem" class="problem" role="alert">{problem}</p>
      {/if}
      <div class="actions">
        <button type="submit" class="primary" aria-disabled={checking}>
          {checking ? 'Checking key' : 'Connect'}
        </button>
        {#if changing}
          <button type="button" onclick={() => oncancel?.()} disabled={checking}>Cancel</button>
        {/if}
      </div>
    </div>
  </form>
</main>

<style>
  .gate {
    display: grid;
    place-items: center;
    height: 100%;
    overflow-y: auto;
    padding: var(--space-6);
    background: var(--ground);
  }
  .card {
    width: min(100%, 34rem);
    background: var(--panel);
    border: 1px solid var(--rule);
  }
  h1 {
    display: flex;
    justify-content: space-between;
    align-items: center;
    height: calc(var(--bar-h) + 4px);
    padding: 0 var(--space-5);
    background: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  h1 span {
    font-weight: 400;
  }
  .fields {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-6) var(--space-7) var(--space-7);
  }
  p {
    color: var(--text-2);
    line-height: var(--lh);
  }
  code {
    font: inherit;
    color: var(--text);
  }
  .notice {
    color: var(--text);
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--amber-dim);
  }
  label {
    color: var(--text);
    margin-top: var(--space-4);
  }
  #api-key {
    height: calc(var(--bar-h) + 6px);
    padding: 0 var(--space-4);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--amber);
  }
  #api-key:focus-visible {
    outline: 2px solid var(--amber);
    border-color: var(--amber);
  }
  #api-key[aria-invalid='true'] {
    border-color: var(--down);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .check input {
    margin: 0;
  }
  .hint {
    font-size: var(--fs-2);
    color: var(--text-3);
  }
  .problem {
    color: var(--text);
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--down);
  }
  .actions {
    display: flex;
    gap: var(--space-4);
    margin-top: var(--space-4);
  }
  button {
    height: calc(var(--bar-h) + 6px);
    padding: 0 var(--space-6);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  button.primary {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  button.primary:hover:not([aria-disabled='true']) {
    background: var(--amber-hover);
  }
  button.primary:focus-visible {
    outline: 2px solid var(--text);
    outline-offset: 2px;
  }
  button:disabled,
  button[aria-disabled='true'] {
    opacity: 0.6;
  }
</style>
