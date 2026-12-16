<script lang="ts">
  import type { AnyField, SettingValue } from './define';
  import { panelDef } from './registry';
  import type { PanelInstance } from '../state/workspace';
  import { workspaces } from '../state/workspaces.svelte';

  let { panel, onclose }: { panel: PanelInstance; onclose: () => void } = $props();

  const fields = $derived(
    Object.entries(panelDef(panel.kind).fields as Record<string, AnyField>).filter(
      ([, field]) => !field.hidden,
    ),
  );
  const values = $derived(panel.settings as Record<string, SettingValue>);
  const formId = $derived(`settings-${panel.id}`);

  function set(key: string, value: SettingValue) {
    workspaces.updateSettings(panel.id, { [key]: value });
  }

  function toggleFlag(key: string, flag: string, on: boolean) {
    const current = (values[key] as readonly string[] | undefined) ?? [];
    set(key, on ? [...current, flag] : current.filter((v) => v !== flag));
  }
</script>

<form
  class="settings"
  id={formId}
  aria-label="Settings"
  onsubmit={(e) => {
    e.preventDefault();
    onclose();
  }}
>
  {#each fields as [key, field] (key)}
    {@const id = `${formId}-${key}`}
    {#if field.type === 'flags'}
      <fieldset>
        <legend>{field.label}</legend>
        {#each field.options as option (option.value)}
          <label class="check">
            <input
              type="checkbox"
              checked={((values[key] as readonly string[] | undefined) ?? []).includes(
                option.value,
              )}
              onchange={(e) => toggleFlag(key, option.value, e.currentTarget.checked)}
            />
            {option.label}
          </label>
        {/each}
      </fieldset>
    {:else if field.type === 'bool'}
      <label class="check">
        <input
          type="checkbox"
          checked={values[key] === true}
          onchange={(e) => set(key, e.currentTarget.checked)}
        />
        {field.label}
      </label>
    {:else}
      <div class="row">
        <label for={id}>{field.label}</label>
        {#if field.type === 'enum'}
          <select {id} value={values[key]} onchange={(e) => set(key, e.currentTarget.value)}>
            {#each field.options as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          </select>
        {:else if field.type === 'number'}
          <input
            {id}
            type="number"
            min={field.min}
            max={field.max}
            step={field.step}
            value={values[key]}
            onchange={(e) => {
              const n = e.currentTarget.valueAsNumber;
              if (Number.isFinite(n)) set(key, n);
            }}
          />
        {:else}
          <input
            {id}
            type="text"
            spellcheck="false"
            autocomplete="off"
            placeholder={field.placeholder}
            pattern={field.pattern.source}
            value={values[key]}
            onchange={(e) => set(key, e.currentTarget.value.trim())}
          />
        {/if}
      </div>
    {/if}
  {:else}
    <p class="muted">This function has no settings.</p>
  {/each}
  <div class="actions">
    <button type="submit">Done</button>
  </div>
</form>

<style>
  .settings {
    display: grid;
    gap: var(--space-4);
    padding: var(--space-5);
    max-width: 36rem;
  }
  .row {
    display: grid;
    grid-template-columns: minmax(10rem, 16rem) minmax(8rem, 1fr);
    align-items: center;
    gap: var(--space-4);
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-5);
    margin: 0;
    padding: var(--space-3) var(--space-4) var(--space-4);
    border: 1px solid var(--rule);
  }
  legend {
    padding: 0 var(--space-2);
    color: var(--text-2);
  }
  label {
    color: var(--text-2);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    color: var(--text);
  }
  input[type='number'],
  input[type='text'],
  select {
    min-width: 0;
    height: var(--bar-h);
    padding: 0 var(--space-3);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  input:focus-visible,
  select:focus-visible {
    border-color: var(--amber);
  }
  input[type='checkbox'] {
    margin: 0;
  }
  .actions {
    display: flex;
    justify-content: flex-start;
  }
  button {
    height: var(--bar-h);
    padding: 0 var(--space-5);
    background: var(--amber);
    color: var(--on-amber);
    border: 0;
    font-weight: 700;
  }
  button:hover {
    background: var(--amber-hover);
  }
  button:active {
    background: var(--amber-pressed);
  }
  button:focus-visible {
    outline-color: var(--text);
    outline-offset: 1px;
  }
</style>
