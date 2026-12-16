<script lang="ts">
  import {
    discoverTelegram,
    PATTERNS,
    removeTelegram,
    saveTelegram,
    sendTest,
    type NotifyConfig,
    type TelegramChat,
  } from '../api/notify';
  import ActionNote from './ActionNote.svelte';
  import { attempt, IDLE, notifySettings, type ActionState } from './notify.svelte';
  import './settings.css';

  let { config }: { config: NotifyConfig } = $props();

  const tg = $derived(config.telegram);
  let token = $state('');
  let chatId = $state('');
  let chats = $state<TelegramChat[] | null>(null);
  let botName = $state<string | null>(null);
  let action = $state<ActionState>(IDLE);
  let confirmRemove = $state(false);
  let tried = $state(false);
  let removeTimer: ReturnType<typeof setTimeout> | null = null;

  $effect.pre(() => {
    if (chatId === '' && tg.chat_id) chatId = tg.chat_id;
  });

  const busy = $derived(action.phase === 'busy');
  const tokenError = $derived(
    token !== '' && !PATTERNS.botToken.test(token.trim())
      ? 'A bot token is digits, a colon, then 30 to 64 letters, digits, _ or -.'
      : tried && token === '' && !tg.configured
        ? 'Paste the token from BotFather first.'
        : null,
  );
  const chatError = $derived(
    tried && chatId === ''
      ? 'Pick a chat: press Find my chat, or type its ID.'
      : chatId !== '' && !PATTERNS.chatId.test(chatId.trim())
        ? 'A chat ID is a whole number; groups start with a minus sign.'
        : null,
  );
  const chatOptions = $derived.by(() => {
    const list = [...(chats ?? [])];
    if (tg.chat_id && !list.some((c) => c.id === tg.chat_id)) {
      list.unshift({ id: tg.chat_id, title: 'Current chat', type: '' });
    }
    return list;
  });

  async function discover() {
    tried = false;
    if (token.trim() === '' || !PATTERNS.botToken.test(token.trim())) {
      action = { phase: 'failed', message: 'Paste a valid bot token, then press Find my chat.' };
      return;
    }
    const found = await attempt(
      'Asking Telegram for chats',
      (s) => (action = s),
      () => discoverTelegram(token.trim()),
      (r) =>
        r.chats.length === 0
          ? `No chats yet. Send any message to @${r.botUsername} in Telegram, then press Find my chat again.`
          : `@${r.botUsername} sees ${r.chats.length} ${r.chats.length === 1 ? 'chat' : 'chats'}. Pick one and save.`,
    );
    if (!found) return;
    chats = found.chats;
    botName = found.botUsername;
    if (found.chats.length === 1) chatId = found.chats[0]!.id;
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    tried = true;
    if (tokenError || chatError) return;
    const saved = await attempt(
      'Saving',
      (s) => (action = s),
      () => saveTelegram(chatId.trim(), token.trim() || undefined),
      (c) =>
        `Saved. Alerts go to chat ${c.telegram.chat_id ?? chatId} through @${c.telegram.bot_username ?? 'your bot'}.`,
    );
    if (!saved) return;
    token = '';
    tried = false;
    notifySettings.accept(saved);
  }

  async function test() {
    await attempt(
      'Sending a test message',
      (s) => (action = s),
      () => sendTest('telegram'),
      (r) =>
        r.delivered
          ? 'Test message sent. Check Telegram.'
          : `Not delivered: ${r.error ?? 'no reason given'}.`,
    );
  }

  async function remove() {
    if (!confirmRemove) {
      confirmRemove = true;
      removeTimer = setTimeout(() => (confirmRemove = false), 5000);
      return;
    }
    if (removeTimer) clearTimeout(removeTimer);
    confirmRemove = false;
    const cleared = await attempt(
      'Removing',
      (s) => (action = s),
      () => removeTelegram(),
      () => 'Telegram removed. The server forgot the bot token.',
    );
    if (!cleared) return;
    chatId = '';
    chats = null;
    notifySettings.accept(cleared);
  }
</script>

<form class="settings-form" aria-labelledby="tg-title" onsubmit={save} novalidate>
  <h3 id="tg-title" class="title">Telegram</h3>
  <p class="settings-state" role="status">
    {#if tg.configured}
      <b>Connected</b> to chat {tg.chat_id ?? 'unknown'} through @{tg.bot_username ?? 'unknown'},
      token ending {tg.token_hint ?? '????'}.
    {:else}
      Not set up.
    {/if}
  </p>
  <ol class="settings-steps">
    <li>
      In Telegram, open a chat with <strong>@BotFather</strong> and send <strong>/newbot</strong>.
      Pick a name and a username ending in bot.
    </li>
    <li>BotFather replies with a token. Paste it below.</li>
    <li>Send any message to your new bot, or add it to a group and post there.</li>
    <li>Press <strong>Find my chat</strong>, pick the chat, then <strong>Save</strong>.</li>
  </ol>
  <div class="settings-field">
    <label for="tg-token">
      Bot token{tg.configured ? ' (leave empty to keep the saved one)' : ''}
    </label>
    <input
      id="tg-token"
      class="settings-input"
      type="password"
      autocomplete="off"
      spellcheck="false"
      placeholder={tg.configured ? `Saved, ending ${tg.token_hint ?? '????'}` : '123456789:AA...'}
      aria-invalid={tokenError !== null}
      aria-describedby={tokenError ? 'tg-token-error' : undefined}
      bind:value={token}
    />
    {#if tokenError}<p class="settings-error" id="tg-token-error">{tokenError}</p>{/if}
  </div>
  <div class="settings-actions">
    <button type="button" class="settings-btn" disabled={busy} onclick={discover}>
      Find my chat
    </button>
    {#if botName}<span class="settings-help">Bot @{botName}</span>{/if}
  </div>
  <div class="settings-field">
    {#if chatOptions.length > 0}
      <label for="tg-chat">Chat</label>
      <select
        id="tg-chat"
        class="settings-select"
        aria-invalid={chatError !== null}
        aria-describedby={chatError ? 'tg-chat-error' : undefined}
        bind:value={chatId}
      >
        <option value="" disabled>Pick a chat</option>
        {#each chatOptions as chat (chat.id)}
          <option value={chat.id}>
            {chat.title}{chat.type ? ` (${chat.type})` : ''}, {chat.id}
          </option>
        {/each}
      </select>
    {:else}
      <label for="tg-chat">Chat ID</label>
      <input
        id="tg-chat"
        class="settings-input"
        type="text"
        inputmode="numeric"
        autocomplete="off"
        placeholder="Filled by Find my chat"
        aria-invalid={chatError !== null}
        aria-describedby={chatError ? 'tg-chat-error' : undefined}
        bind:value={chatId}
      />
    {/if}
    {#if chatError}<p class="settings-error" id="tg-chat-error">{chatError}</p>{/if}
  </div>
  <div class="settings-actions">
    <button type="submit" class="settings-btn primary" disabled={busy}>Save</button>
    <button type="button" class="settings-btn" disabled={busy || !tg.configured} onclick={test}>
      Send test
    </button>
    {#if tg.configured}
      <button type="button" class="settings-btn" disabled={busy} onclick={remove}>
        {confirmRemove ? 'Confirm remove' : 'Remove'}
      </button>
    {/if}
  </div>
  <ActionNote state={action} />
</form>

<style>
  .title {
    color: var(--amber);
    font-weight: 700;
  }
</style>
