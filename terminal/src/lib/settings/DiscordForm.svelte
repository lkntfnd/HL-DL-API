<script lang="ts">
  import { PATTERNS, removeDiscord, saveDiscord, sendTest, type NotifyConfig } from '../api/notify';
  import ActionNote from './ActionNote.svelte';
  import { attempt, IDLE, notifySettings, type ActionState } from './notify.svelte';
  import { tick } from 'svelte';
  import './settings.css';

  let { config }: { config: NotifyConfig } = $props();

  const dc = $derived(config.discord);
  let url = $state('');
  let mention = $state('');
  let action = $state<ActionState>(IDLE);
  let confirmRemove = $state(false);
  let tried = $state(false);
  let mentionSeeded = false;

  $effect.pre(() => {
    if (mentionSeeded) return;
    mentionSeeded = true;
    mention = dc.mention_user_id ?? '';
  });

  const busy = $derived(action.phase === 'busy');
  const locked = $derived(!config.editable);
  const urlError = $derived(
    url !== '' && !PATTERNS.webhookUrl.test(url.trim())
      ? 'Use the webhook URL Discord copies: https://discord.com/api/webhooks/<id>/<token>.'
      : tried && url === '' && !dc.configured
        ? 'Paste the webhook URL first.'
        : null,
  );
  const mentionError = $derived(
    mention.trim() !== '' && !PATTERNS.mentionId.test(mention.trim())
      ? 'A Discord user ID is 15 to 22 digits.'
      : null,
  );

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (busy || locked) return;
    tried = true;
    if (urlError || mentionError) {
      action = { phase: 'failed', message: 'Fix the marked field.' };
      await tick();
      document.getElementById(urlError ? 'dc-url' : 'dc-mention')?.focus();
      return;
    }
    const saved = await attempt(
      'Saving',
      (s) => (action = s),
      () => saveDiscord(mention.trim() || null, url.trim() || undefined),
      (c) =>
        c.discord.mention_user_id
          ? `Saved. Alerts mention user ${c.discord.mention_user_id}.`
          : 'Saved. Alerts post to the webhook channel.',
    );
    if (!saved) return;
    url = '';
    tried = false;
    notifySettings.accept(saved);
  }

  async function test() {
    if (busy || locked) return;
    if (!dc.configured) {
      action = { phase: 'failed', message: 'Save a webhook URL first, then send a test.' };
      return;
    }
    await attempt(
      'Sending a test message',
      (s) => (action = s),
      () => sendTest('discord'),
      (r) =>
        r.delivered
          ? 'Test message sent. Check the Discord channel.'
          : `Not delivered: ${r.error ?? 'no reason given'}.`,
    );
  }

  async function remove() {
    if (busy || locked) return;
    if (!confirmRemove) {
      confirmRemove = true;
      action = { phase: 'idle' };
      return;
    }
    confirmRemove = false;
    const cleared = await attempt(
      'Removing',
      (s) => (action = s),
      () => removeDiscord(),
      () => 'Discord removed. The server forgot the webhook URL.',
    );
    if (!cleared) return;
    mention = '';
    notifySettings.accept(cleared);
    await tick();
    document.getElementById('dc-url')?.focus();
  }
</script>

<form class="settings-form" aria-labelledby="dc-title" onsubmit={save} novalidate>
  <h4 id="dc-title" class="title">Discord</h4>
  <p class="settings-state">
    {#if dc.configured}
      <b>Connected</b> to a webhook ending {dc.url_hint ?? '????'}{dc.mention_user_id
        ? `, mentioning user ${dc.mention_user_id}`
        : ''}.
    {:else}
      Not set up.
    {/if}
  </p>
  <ol class="settings-steps">
    <li>
      In Discord, open the channel settings: <strong>Integrations</strong>, then
      <strong>Webhooks</strong>, then <strong>New Webhook</strong>.
    </li>
    <li>Press <strong>Copy Webhook URL</strong> and paste it below.</li>
  </ol>
  <div class="settings-field">
    <label for="dc-url">
      Webhook URL{dc.configured ? ' (leave empty to keep the saved one)' : ' (required)'}
    </label>
    <input
      id="dc-url"
      class="settings-input"
      type="password"
      autocomplete="off"
      spellcheck="false"
      aria-required={!dc.configured}
      readonly={locked}
      placeholder={dc.configured
        ? `Saved, ending ${dc.url_hint ?? '????'}`
        : 'https://discord.com/api/webhooks/...'}
      aria-invalid={urlError !== null}
      aria-describedby={urlError ? 'dc-url-error' : undefined}
      bind:value={url}
    />
    {#if urlError}<p class="settings-error" id="dc-url-error">{urlError}</p>{/if}
  </div>
  <div class="settings-field">
    <label for="dc-mention">User ID to mention (optional)</label>
    <input
      id="dc-mention"
      class="settings-input"
      type="text"
      inputmode="numeric"
      autocomplete="off"
      readonly={locked}
      placeholder="Empty: no mention"
      aria-invalid={mentionError !== null}
      aria-describedby={mentionError ? 'dc-mention-error dc-mention-help' : 'dc-mention-help'}
      bind:value={mention}
    />
    {#if mentionError}<p class="settings-error" id="dc-mention-error">{mentionError}</p>{/if}
    <p class="settings-help" id="dc-mention-help">
      To get your ID, turn on <strong>Developer Mode</strong> in Discord (User Settings, Advanced),
      then right-click your name and choose <strong>Copy User ID</strong>. Alerts then ping only
      you.
    </p>
  </div>
  <div class="settings-actions">
    <button type="submit" class="settings-btn primary" aria-disabled={busy || locked}>Save</button>
    <button
      type="button"
      class="settings-btn"
      aria-disabled={busy || locked || !dc.configured}
      aria-describedby={dc.configured ? undefined : 'dc-test-hint'}
      onclick={test}
    >
      Send test
    </button>
    {#if dc.configured}
      <button
        type="button"
        class="settings-btn"
        aria-disabled={busy || locked}
        onclick={remove}
        onblur={() => (confirmRemove = false)}
      >
        {confirmRemove ? 'Confirm remove' : 'Remove'}
      </button>
    {:else}
      <span class="settings-help" id="dc-test-hint">Send test works once Discord is saved.</span>
    {/if}
  </div>
  <ActionNote
    state={confirmRemove
      ? {
          phase: 'ask',
          message: 'Press Confirm remove to delete the saved webhook. Moving away cancels.',
        }
      : action}
  />
</form>

<style>
  .title {
    color: var(--amber);
    font-weight: 700;
  }
</style>
