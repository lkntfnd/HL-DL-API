<script lang="ts">
  import { readPrefs, writePrefs } from '../state/prefs';
  import { browserNotificationsSupported, openPriceTab } from '../state/price-alert-actions';
  import './settings.css';

  const supported = browserNotificationsSupported();
  let on = $state(readPrefs().browserNotify && supported && Notification.permission === 'granted');
  let note = $state('');

  async function toggle(want: boolean) {
    note = '';
    if (!want) {
      on = false;
      writePrefs({ browserNotify: false });
      return;
    }
    on = false;
    if (!supported) {
      note = 'This browser has no notifications.';
      return;
    }
    if (Notification.permission === 'denied') {
      note = 'Notifications are blocked for this site. Allow them in the browser settings first.';
      return;
    }
    const permission =
      Notification.permission === 'granted' ? 'granted' : await Notification.requestPermission();
    if (permission !== 'granted') {
      note = 'The browser did not allow notifications, so this stays off.';
      return;
    }
    on = true;
    if (!writePrefs({ browserNotify: true })) {
      note = 'This browser blocks local storage; the choice lasts until the tab closes.';
    }
  }
</script>

<section class="price" aria-labelledby="price-alerts-title">
  <h4 id="price-alerts-title" class="settings-label">Price alerts</h4>
  <p class="settings-help">
    Set them on a chart (Alt+click or right-click) or with <code>BTC ALERT 45000</code>. A fired
    alert always shows in this terminal and goes to the channels you chose when you set it.
  </p>
  <label class="settings-check">
    <input
      type="checkbox"
      checked={on}
      aria-describedby="price-alerts-note"
      onchange={(e) => void toggle(e.currentTarget.checked)}
    />
    Also show a browser notification
  </label>
  <p class="settings-help" id="price-alerts-note" role="status">{note}</p>
  <div>
    <button type="button" class="link" onclick={openPriceTab}>Open the Price tab</button>
  </div>
</section>

<style>
  .price {
    display: grid;
    gap: var(--space-3);
    max-width: 46rem;
    margin-top: var(--space-7);
  }
  .price h4 {
    margin: 0;
  }
  code {
    color: var(--amber);
    font: inherit;
    font-weight: 700;
  }
  .link {
    min-height: 24px;
    padding: 0;
    background: transparent;
    border: 0;
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--amber-hover);
  }
  @media (pointer: coarse) {
    .link {
      min-height: 44px;
    }
  }
</style>
