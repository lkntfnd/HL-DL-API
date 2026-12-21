<script lang="ts">
  import { onMount } from 'svelte';
  import DiscordForm from './DiscordForm.svelte';
  import { notifySettings } from './notify.svelte';
  import PriceAlertSettings from './PriceAlertSettings.svelte';
  import RulesTable from './RulesTable.svelte';
  import TelegramForm from './TelegramForm.svelte';
  import './settings.css';

  let mounted = $state(false);

  onMount(() => {
    mounted = true;
    void notifySettings.refresh();
  });

  const load = $derived(notifySettings.load);
</script>

<p class="visually-hidden" role="status">
  {mounted && load.phase === 'loading' ? 'Loading the notification settings from the server.' : ''}
</p>
{#if load.phase === 'loading'}
  <p class="settings-state" aria-hidden="true">
    Loading the notification settings from the server.
  </p>
{:else if load.phase === 'failed'}
  <div class="settings-actions" role="alert">
    <p class="settings-state">Could not load the notification settings. {load.message}</p>
    <button type="button" class="settings-btn" onclick={() => void notifySettings.refresh()}>
      Retry
    </button>
  </div>
{:else}
  {@const config = load.config}
  {#if !config.editable}
    <div class="readonly" id="notify-readonly" role="note">
      <p><strong>Read only.</strong></p>
      {#if config.reason === 'admin_required'}
        <p>
          Your API key can read these settings but not change them. Changes need an admin key: put
          the hash of a key in <code>HLDL_ADMIN_KEY_HASHES</code> on the server, restart it, and sign
          in here with that key (Account, Change key).
        </p>
      {:else if config.reason === 'persistence_required'}
        <p>
          The server has nowhere to store channels and rules. Set <code>HLDL_DATA_DIR</code> to a
          writable directory and restart hldl-server; the settings are then kept in
          <code>notify.json</code> there.
        </p>
      {:else}
        <p>The server does not allow changes to notification settings.</p>
      {/if}
      <p>Rules from the server's alerts file keep working either way.</p>
    </div>
  {/if}
  <fieldset class="channels" aria-describedby={config.editable ? undefined : 'notify-readonly'}>
    <legend class="visually-hidden">Notification channels and rules</legend>
    <div class="pair">
      <TelegramForm {config} />
      <DiscordForm {config} />
    </div>
    <RulesTable {config} />
  </fieldset>
  <PriceAlertSettings />
{/if}

<style>
  .readonly {
    display: grid;
    gap: var(--space-2);
    max-width: 70ch;
    margin-bottom: var(--space-6);
    padding: var(--space-4) var(--space-5);
    background: var(--amber-wash);
    border: 1px solid var(--amber-dim);
    color: var(--text);
  }
  .readonly strong {
    color: var(--amber);
  }
  code {
    color: var(--amber);
    font: inherit;
    font-weight: 700;
  }
  .channels {
    display: grid;
    gap: var(--space-7);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 26rem), 1fr));
    gap: var(--space-7);
    align-items: start;
  }
</style>
